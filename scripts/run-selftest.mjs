#!/usr/bin/env node
//
// Run web/_selftest.html headless and print its pass/fail list.
//
//   node scripts/run-selftest.mjs
//   node scripts/run-selftest.mjs --keep                  leave the servers running
//   node scripts/run-selftest.mjs --page _other.html      drive a different harness
//   node scripts/run-selftest.mjs --proxy https://svc      serve /gw/ against a service
//
// Starts what the harness needs — serve-web.py for web/ and the mock gateway the
// HTTP-adapter checks dial — drives Chrome over the DevTools protocol, and exits
// non-zero if anything failed. Any page that ends by writing "N passed, N failed"
// into #out can be driven with --page.
//
// Chrome's --virtual-time-budget is not usable here: it pauses the clock while a
// fetch is in flight, so a suite that makes real requests never reaches the end of
// its budget. This polls the page in real time instead.
//
// Requires: python3, and Chrome or Chromium installed. No npm dependencies.

import { spawn } from 'node:child_process';
import { existsSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const STATIC_PORT = 8787;
const GATEWAY_PORT = 8788;
const DEBUG_PORT = 9222;
const TIMEOUT_MS = 60_000;

/** `--flag value`, or a default. */
function flag(name, fallback) {
  const at = process.argv.indexOf(`--${name}`);
  return at === -1 ? fallback : (process.argv[at + 1] ?? fallback);
}

const pageFile = flag('page', '_selftest.html');
const proxyUpstream = flag('proxy', '');
const PAGE = `http://127.0.0.1:${STATIC_PORT}/${pageFile}`;

const CHROME_CANDIDATES = [
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  '/Applications/Chromium.app/Contents/MacOS/Chromium',
  '/usr/bin/google-chrome',
  '/usr/bin/chromium',
  '/usr/bin/chromium-browser',
];

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const children = [];

function start(command, args, name) {
  const child = spawn(command, args, { cwd: root, stdio: ['ignore', 'pipe', 'pipe'] });
  child.on('error', (e) => console.error(`${name}: ${e.message}`));
  children.push(child);
  return child;
}

function stopAll() {
  for (const child of children) child.kill('SIGTERM');
}

/** Wait for an HTTP endpoint to answer at all. */
async function waitForHttp(url, what) {
  for (let i = 0; i < 100; i++) {
    try {
      await fetch(url);
      return;
    } catch {
      await sleep(100);
    }
  }
  throw new Error(`${what} did not come up at ${url}`);
}

/** One Runtime.evaluate over a fresh-enough DevTools connection. */
function evaluate(socket, id, expression) {
  return new Promise((resolvePromise, rejectPromise) => {
    const onMessage = (event) => {
      const message = JSON.parse(event.data);
      if (message.id !== id) return;
      socket.removeEventListener('message', onMessage);
      if (message.error) return rejectPromise(new Error(message.error.message));
      resolvePromise(message.result?.result?.value);
    };
    socket.addEventListener('message', onMessage);
    socket.send(
      JSON.stringify({ id, method: 'Runtime.evaluate', params: { expression, returnByValue: true } }),
    );
  });
}

async function main() {
  const chrome = CHROME_CANDIDATES.find((path) => existsSync(path));
  if (!chrome) {
    console.error('error: no Chrome or Chromium found. Looked in:');
    for (const path of CHROME_CANDIDATES) console.error(`  ${path}`);
    process.exit(2);
  }

  if (!existsSync(resolve(root, 'web/pkg/ussd_simulator.js'))) {
    console.error('error: web/pkg is missing — run ./scripts/build-web.sh first.');
    process.exit(2);
  }

  const serveArgs = ['scripts/serve-web.py', '--port', String(STATIC_PORT)];
  if (proxyUpstream) serveArgs.push('--proxy', proxyUpstream);

  start('python3', serveArgs, 'static server');
  start('python3', ['scripts/mock-gateway.py', '--port', String(GATEWAY_PORT)], 'mock gateway');

  await waitForHttp(`http://127.0.0.1:${STATIC_PORT}/index.html`, 'static server');
  await waitForHttp(`http://127.0.0.1:${GATEWAY_PORT}/health`, 'mock gateway');

  start(
    chrome,
    [
      '--headless=new',
      '--disable-gpu',
      `--remote-debugging-port=${DEBUG_PORT}`,
      '--user-data-dir=/tmp/ussd-selftest-profile',
      '--no-first-run',
      '--no-default-browser-check',
      PAGE,
    ],
    'chrome',
  );

  await waitForHttp(`http://127.0.0.1:${DEBUG_PORT}/json/version`, 'chrome');

  // The harness page, not its iframe — that is where the results are written.
  let target = null;
  for (let i = 0; i < 100 && !target; i++) {
    const targets = await fetch(`http://127.0.0.1:${DEBUG_PORT}/json/list`).then((r) => r.json());
    target = targets.find((t) => t.type === 'page' && t.url.includes(pageFile));
    if (!target) await sleep(100);
  }
  if (!target) throw new Error('Chrome never opened the self-test page.');

  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((r, reject) => {
    socket.addEventListener('open', r, { once: true });
    socket.addEventListener('error', () => reject(new Error('DevTools socket failed')), { once: true });
  });

  const deadline = Date.now() + TIMEOUT_MS;
  let output = '';
  let id = 1;

  while (Date.now() < deadline) {
    output = (await evaluate(socket, id++, "document.getElementById('out').textContent")) ?? '';
    if (/\d+ passed, \d+ failed/.test(output)) break;
    await sleep(250);
  }

  socket.close();

  if (!/\d+ passed, \d+ failed/.test(output)) {
    console.log(output || '(no output)');
    throw new Error(`self-test did not finish within ${TIMEOUT_MS / 1000}s`);
  }

  console.log(output);
  const failed = Number(output.match(/(\d+) failed/)[1]);
  return failed === 0 ? 0 : 1;
}

const keep = process.argv.includes('--keep');

main()
  .then((code) => {
    if (!keep) stopAll();
    process.exit(code);
  })
  .catch((e) => {
    console.error(`error: ${e.message}`);
    if (!keep) stopAll();
    process.exit(2);
  });
