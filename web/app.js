// USSD Simulator — browser frontend.
//
// This file is deliberately thin: no USSD logic lives here. Parsing, the session
// state machine, flow validation, and both log formats all come from the same
// Rust core the terminal build uses, reached through ./pkg. Everything below is
// DOM wiring and localStorage.
//
// Note on rendering: flow text is authored by whoever wrote the config, and
// configs get shared as files. It is only ever written with textContent — never
// innerHTML — so a flow can't inject markup into the page.

import init, {
  Simulator,
  config_to_yaml,
  default_config,
  flow_to_yaml,
  parse_flow_yaml,
  parse_yaml_config,
  validate_config,
} from './pkg/ussd_simulator.js';

const LS_KEY = 'ussd-sim.v1';

/** @type {{activeId: string|null, items: {id: string, config: any}[]}} */
let store = { activeId: null, items: [] };
let config = null; // working copy of the selected config
let sim = null;
let lastState = null;
let ticker = null;
let flowHasErrors = true;
let errors = [];
// True while a turn is awaiting its adapter. Mock turns resolve in the same tick;
// an HTTP turn can take seconds, and the controls stay locked until it lands.
let inFlight = false;

const $ = (id) => document.getElementById(id);

function el(tag, cls, text) {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  if (text !== undefined) node.textContent = text;
  return node;
}

const msg = (e) => String((e && e.message) || e);

// ── Persistence ───────────────────────────────────────────────────────────────

function loadStore() {
  try {
    const raw = localStorage.getItem(LS_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw);
    if (!parsed || !Array.isArray(parsed.items) || parsed.items.length === 0) return null;
    return parsed;
  } catch {
    return null; // corrupt or unavailable — fall back to a fresh store
  }
}

function saveStore() {
  try {
    localStorage.setItem(LS_KEY, JSON.stringify(store));
  } catch (e) {
    pushError(`Could not save to localStorage: ${msg(e)}`);
  }
}

const newId = () => `c${Date.now().toString(36)}${Math.random().toString(36).slice(2, 7)}`;

function activeItem() {
  return store.items.find((i) => i.id === store.activeId) ?? store.items[0];
}

// ── Config ⇄ form ─────────────────────────────────────────────────────────────

function parseHeaders(text) {
  const out = {};
  for (const line of text.split('\n')) {
    const trimmed = line.trim();
    if (!trimmed) continue;
    const at = trimmed.indexOf(':');
    if (at <= 0) continue;
    out[trimmed.slice(0, at).trim()] = trimmed.slice(at + 1).trim();
  }
  return out;
}

function headersToText(headers) {
  return Object.entries(headers ?? {})
    .map(([k, v]) => `${k}: ${v}`)
    .join('\n');
}

function clampInt(value, min, max, fallback) {
  const n = parseInt(value, 10);
  if (Number.isNaN(n)) return fallback;
  return Math.min(max, Math.max(min, n));
}

function writeForm() {
  $('f-name').value = config.name ?? '';
  $('f-msisdn').value = config.msisdn ?? '';
  $('f-code').value = config.service_code ?? '';
  $('f-timeout').value = config.transport?.timeout_secs ?? 30;
  $('f-textmode').value = config.transport?.text_mode ?? 'chained';
  $('f-adapter').value = config.transport?.adapter ?? 'mock';
  $('f-url').value = config.transport?.url ?? '';
  $('f-headers').value = headersToText(config.transport?.headers);

  let flowYaml = '';
  if (config.mock_flow) {
    try {
      flowYaml = flow_to_yaml(JSON.stringify(config.mock_flow));
    } catch (e) {
      pushError(`Could not render flow: ${msg(e)}`);
    }
  }
  $('f-flow').value = flowYaml;
}

/** Pull the scalar fields out of the form. The flow comes from validateFlow(). */
function readForm() {
  config.name = $('f-name').value.trim() || 'Untitled';
  config.msisdn = $('f-msisdn').value.trim();
  config.service_code = $('f-code').value.trim();
  config.transport.timeout_secs = clampInt($('f-timeout').value, 1, 3600, 30);
  config.transport.text_mode = $('f-textmode').value;
  config.transport.adapter = $('f-adapter').value;
  const url = $('f-url').value.trim();
  config.transport.url = url === '' ? null : url;
  config.transport.headers = parseHeaders($('f-headers').value);
}

// ── Flow editor ───────────────────────────────────────────────────────────────

function validateFlow() {
  const list = $('flow-issues');
  list.replaceChildren();

  let flow;
  try {
    flow = parse_flow_yaml($('f-flow').value);
  } catch (e) {
    flowHasErrors = true;
    list.append(issueNode({ severity: 'error', node: null, message: msg(e) }));
    updateControls();
    return;
  }

  config.mock_flow = flow;

  let issues = [];
  try {
    issues = validate_config(JSON.stringify(config));
  } catch (e) {
    issues = [{ severity: 'error', node: null, message: msg(e) }];
  }

  flowHasErrors = issues.some((i) => i.severity === 'error');

  if (issues.length === 0) {
    const count = Object.keys(flow.nodes ?? {}).length;
    list.append(issueNode({ severity: 'ok', node: null, message: `Flow is valid — ${count} nodes.` }));
  } else {
    for (const issue of issues) list.append(issueNode(issue));
  }

  updateControls();
}

function issueNode(issue) {
  const li = el('li', issue.severity);
  if (issue.node) {
    li.append(el('span', 'node', issue.node), document.createTextNode(' — '));
  }
  li.append(document.createTextNode(issue.message));
  return li;
}

// ── Session ───────────────────────────────────────────────────────────────────

async function dial() {
  if (inFlight) return;
  readForm();

  // Rejects here mean the config cannot run at all — no mock flow, or an HTTP
  // adapter with no URL.
  try {
    sim = new Simulator(JSON.stringify(config));
  } catch (e) {
    pushError(msg(e));
    return;
  }

  $('event-log').replaceChildren();
  await runTurn(() => sim.dial());
  if (lastState?.is_active) startTicker();
  $('p-input').focus();
}

async function send() {
  if (!sim || inFlight) return;
  const input = $('p-input').value;
  $('p-input').value = '';

  await runTurn(() => sim.send(input));
  $('p-input').focus();
}

/**
 * Await one turn.
 *
 * `dial`/`send` return promises because an HTTP turn goes out over fetch, so the
 * UI is locked for the round trip rather than pretending the answer is instant.
 * A rejection is a turn that never happened; everything else — including a
 * refused menu selection and a failed request — comes back as a result.
 */
async function runTurn(start) {
  const owner = sim;
  inFlight = true;
  updateControls();
  renderState();

  let result = null;
  let failure = null;
  try {
    result = await start();
  } catch (e) {
    failure = e;
  }
  inFlight = false;

  // Switching config mid-request abandons the session it belonged to; a late
  // answer must not paint over the new one.
  if (sim !== owner) return;

  if (failure) {
    pushError(msg(failure));
    renderState();
    updateControls();
    return;
  }
  applyResult(result);
}

function terminate() {
  if (!sim) return;
  try {
    lastState = sim.terminate();
  } catch (e) {
    pushError(msg(e));
    return;
  }
  stopTicker();
  renderState();
  updateControls();
}

function applyResult(result) {
  lastState = result.state;
  if (result.turn) appendTurn(result.turn);
  if (!result.ok && result.error) pushError(result.error);
  if (!lastState.is_active) stopTicker();
  renderState();
  updateControls();
}

function startTicker() {
  stopTicker();
  ticker = setInterval(() => {
    if (!sim) return stopTicker();
    try {
      lastState = sim.state();
    } catch {
      return stopTicker();
    }
    if (!lastState.is_active) stopTicker();
    renderState();
  }, 1000);
}

function stopTicker() {
  if (ticker !== null) clearInterval(ticker);
  ticker = null;
}

// ── Rendering ─────────────────────────────────────────────────────────────────

function renderState() {
  const s = lastState;

  $('i-status').textContent = s?.status ?? 'IDLE';
  $('i-key').textContent = s?.session_key || '—';
  $('i-turns').textContent = s?.turn_count ?? 0;
  $('i-elapsed').textContent = `${s?.elapsed_secs ?? 0}s`;

  // The engine only notices expiry on the next send, so the countdown reaching
  // zero is reported as "expired" rather than pretending the state has changed.
  if (s?.is_active) {
    $('i-timeleft').textContent = s.time_left_secs > 0 ? `${s.time_left_secs}s` : 'expired';
  } else {
    $('i-timeleft').textContent = '—';
  }

  $('p-code').textContent = config.service_code || '—';

  const screen = $('p-screen');
  if (s?.display_text) {
    screen.textContent = s.display_text;
    screen.classList.remove('placeholder');
  } else {
    screen.textContent = 'No active session.\n\nPress Dial to begin.';
    screen.classList.add('placeholder');
  }

  const badge = $('p-badge');
  let type = 'IDLE';
  let cls = '';
  if (inFlight) {
    type = '•••';
    cls = 'pending';
  } else if (s?.is_active) {
    type = 'CON';
    cls = 'con';
  } else if (s?.error) {
    type = 'ERR';
    cls = 'err';
  } else if (s?.status === 'ENDED') {
    type = 'END';
    cls = 'end';
  } else if (s?.status === 'TIMED OUT') {
    type = 'T/O';
    cls = 'err';
  }
  badge.textContent = type;
  badge.className = `badge-type ${cls}`;

  if (inFlight) {
    $('p-hint').textContent = 'Waiting for the service…';
  } else {
    $('p-hint').textContent = s?.is_active
      ? 'Type a selection and press Enter.'
      : 'Press Dial to start a session.';
  }
}

function appendTurn(turn) {
  const cls = turn.response_type === 'CON' ? 'con' : turn.response_type === 'END' ? 'end' : 'err';
  const entry = el('div', `entry ${cls}`);

  const head = el('div', 'entry-head');
  head.append(el('span', 'time', turn.time));
  head.append(el('span', 'dir', turn.direction));
  head.append(el('span', '', `#${turn.number}`));
  if (turn.user_input) head.append(el('span', '', `"${turn.user_input}"`));
  head.append(el('span', '', `[${turn.response_type}]`));
  entry.append(head);

  entry.append(el('pre', 'entry-body', turn.display_text));

  const meta = [];
  if (turn.latency_ms > 0) meta.push(`${turn.latency_ms}ms`);
  if (turn.http_status > 0) meta.push(`HTTP ${turn.http_status}`);
  if (meta.length) entry.append(el('div', 'entry-meta', meta.join('   ')));

  const details = document.createElement('details');
  details.append(el('summary', '', 'raw request'));
  details.append(el('pre', '', JSON.stringify(turn.raw_request, null, 2)));
  entry.append(details);

  const log = $('event-log');
  log.append(entry);
  log.scrollTop = log.scrollHeight;
}

function pushError(text) {
  errors.push({ time: new Date().toLocaleTimeString(), text });
  renderErrors();
}

function renderErrors() {
  $('error-count').textContent = String(errors.length);
  $('error-count').classList.toggle('has-errors', errors.length > 0);

  const list = $('error-list');
  list.replaceChildren();
  for (const e of errors.slice().reverse()) {
    const li = el('li');
    li.append(el('span', 'time', e.time));
    li.append(document.createTextNode(e.text));
    list.append(li);
  }
  if (errors.length > 0) $('error-panel').hidden = false;
}

function updateControls() {
  const isMock = config.transport?.adapter === 'mock';
  const hasUrl = Boolean((config.transport?.url ?? '').trim());

  // The mock adapter needs a clean flow; an HTTP adapter needs a URL and doesn't
  // care about the flow at all.
  const warn = $('adapter-warn');
  warn.hidden = isMock;
  warn.classList.toggle('error', !hasUrl);
  if (!isMock) {
    warn.textContent = hasUrl
      ? 'Dialled from this page, so the endpoint must allow CORS for this origin. ' +
        'Failures name the likely cause.'
      : 'Set a URL to dial this adapter.';
  }

  $('btn-dial').disabled = inFlight || (isMock ? flowHasErrors : !hasUrl);

  const active = Boolean(lastState?.is_active) && !inFlight;
  $('p-input').disabled = !active;
  $('btn-send').disabled = !active;
  $('btn-terminate').disabled = !active;

  const hasTurns = (lastState?.turn_count ?? 0) > 0;
  $('btn-jsonl').disabled = !hasTurns;
  $('btn-txt').disabled = !hasTurns;
}

// ── Downloads ─────────────────────────────────────────────────────────────────

function download(filename, text) {
  const url = URL.createObjectURL(new Blob([text], { type: 'text/plain;charset=utf-8' }));
  const a = el('a');
  a.href = url;
  a.download = filename;
  document.body.append(a);
  a.click();
  a.remove();
  URL.revokeObjectURL(url);
}

const slug = (s) => (s || 'config').toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '');

// ── Config list ───────────────────────────────────────────────────────────────

function renderConfigList() {
  const select = $('config-select');
  select.replaceChildren();
  for (const item of store.items) {
    const option = el('option', '', item.config.name || 'Untitled');
    option.value = item.id;
    if (item.id === store.activeId) option.selected = true;
    select.append(option);
  }
  $('btn-delete').disabled = store.items.length <= 1;
}

function selectConfig(id) {
  store.activeId = id;
  const item = activeItem();
  store.activeId = item.id;
  // Deep copy so edits are discardable until Save.
  config = JSON.parse(JSON.stringify(item.config));

  sim = null;
  lastState = null;
  stopTicker();
  $('event-log').replaceChildren();

  renderConfigList();
  writeForm();
  validateFlow();
  renderState();
  saveStore();
}

function saveActive() {
  readForm();
  const item = activeItem();
  item.config = JSON.parse(JSON.stringify(config));
  saveStore();
  renderConfigList();
}

// ── Wiring ────────────────────────────────────────────────────────────────────

function debounce(fn, ms) {
  let handle = null;
  return () => {
    if (handle !== null) clearTimeout(handle);
    handle = setTimeout(fn, ms);
  };
}

function wire() {
  $('btn-dial').addEventListener('click', dial);
  $('btn-send').addEventListener('click', send);
  $('btn-terminate').addEventListener('click', terminate);

  $('p-input').addEventListener('keydown', (e) => {
    if (e.key === 'Enter') {
      e.preventDefault();
      send();
    }
  });

  $('btn-jsonl').addEventListener('click', () => {
    if (sim) download(`${sim.session_key}.jsonl`, sim.log_jsonl());
  });
  $('btn-txt').addEventListener('click', () => {
    if (sim) download(`${sim.session_key}.txt`, sim.log_transcript());
  });

  // ── config list ──
  $('config-select').addEventListener('change', (e) => selectConfig(e.target.value));

  $('btn-new').addEventListener('click', () => {
    const fresh = default_config();
    fresh.name = 'New config';
    const item = { id: newId(), config: fresh };
    store.items.push(item);
    selectConfig(item.id);
  });

  $('btn-save').addEventListener('click', saveActive);

  $('btn-delete').addEventListener('click', () => {
    if (store.items.length <= 1) return;
    const item = activeItem();
    if (!confirm(`Delete config "${item.config.name}"? This cannot be undone.`)) return;
    store.items = store.items.filter((i) => i.id !== item.id);
    selectConfig(store.items[0].id);
  });

  // ── import / export ──
  $('btn-export').addEventListener('click', () => {
    readForm();
    try {
      download(`${slug(config.name)}.yaml`, config_to_yaml(JSON.stringify(config)));
    } catch (e) {
      pushError(`Export failed: ${msg(e)}`);
    }
  });

  $('btn-import').addEventListener('click', () => $('file-import').click());

  $('file-import').addEventListener('change', async (e) => {
    const file = e.target.files?.[0];
    if (!file) return;
    e.target.value = ''; // allow re-importing the same filename
    try {
      const imported = parse_yaml_config(await file.text());
      if (!imported.name) imported.name = file.name.replace(/\.(ya?ml)$/i, '');
      const item = { id: newId(), config: imported };
      store.items.push(item);
      selectConfig(item.id);
    } catch (err) {
      pushError(`Import failed: ${msg(err)}`);
    }
  });

  // ── form ──
  const revalidate = debounce(() => {
    readForm();
    validateFlow();
  }, 250);

  $('f-flow').addEventListener('input', revalidate);
  $('f-adapter').addEventListener('change', () => {
    readForm();
    updateControls();
  });
  for (const id of ['f-name', 'f-msisdn', 'f-code', 'f-timeout', 'f-textmode', 'f-url', 'f-headers']) {
    $(id).addEventListener('input', () => {
      readForm();
      renderState();
      updateControls(); // typing a URL is what unblocks Dial for an HTTP adapter
    });
  }
  $('f-name').addEventListener('change', renderConfigList);

  // ── errors ──
  $('btn-errors').addEventListener('click', () => {
    const panel = $('error-panel');
    panel.hidden = !panel.hidden;
  });
  $('btn-close-errors').addEventListener('click', () => {
    $('error-panel').hidden = true;
  });
  $('btn-clear-errors').addEventListener('click', () => {
    errors = [];
    if (sim) sim.clear_errors();
    renderErrors();
    $('error-panel').hidden = true;
  });
  $('btn-clear-log').addEventListener('click', () => $('event-log').replaceChildren());
}

// ── Boot ──────────────────────────────────────────────────────────────────────

async function main() {
  try {
    await init();
  } catch (e) {
    const box = $('boot-error');
    box.hidden = false;
    box.textContent =
      `Failed to load the WebAssembly module.\n\n${msg(e)}\n\n` +
      `Common causes:\n` +
      `  • the server does not serve .wasm as application/wasm\n` +
      `  • the Content-Security-Policy is missing 'wasm-unsafe-eval'\n` +
      `  • ./pkg/ is missing — run the wasm-pack build`;
    return;
  }

  store = loadStore() ?? { activeId: null, items: [] };
  if (store.items.length === 0) {
    store.items = [{ id: newId(), config: default_config() }];
    store.activeId = store.items[0].id;
  }

  wire();
  selectConfig(store.activeId ?? store.items[0].id);
  renderErrors();
  $('error-panel').hidden = true;
}

main();
