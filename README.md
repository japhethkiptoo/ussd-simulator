# ussd-simulator

> A terminal-based USSD service simulator built for developers who are tired of testing with a real phone.

```
┌─ Session Info ──────┬─ 📱 Phone Screen ───────────┬─ Event Log ───────────────────┐
│ Config  SimBank Demo│                              │ 14:32:00 [DIAL] [CON] ⬆ dial  │
│ MSISDN  254712000000│  Welcome to SimBank          │   Welcome to SimBank           │
│ Code    *123#       │  1. Account                  │   1. Account                   │
│ Adapter Mock        │  2. Transfer                 │                                │
│                     │  3. Airtime                  │ 14:32:05 [SEND] [CON] ⬆ "1"   │
│ Status  ACTIVE      │  0. Exit                     │   Account Services             │
│ Key     SIM-2024... │                              │   1. Balance                   │
│ Turns   2           ├──────────────────────────────│   2. Mini Statement            │
│ Elapsed 5s          │ > Input (Enter to send)      │                                │
│                     └──────────────────────────────┘                                │
│  D   Dial                                                                            │
│  S   Save log         Press D to dial  |  E=errors  Q=quit                          │
│  E   Error log                                                                       │
│  Q   Quit                                                                            │
│                                                                                      │
│  No errors                                                                           │
└──────────────────────────────────────────────────────────────────────────────────────┘
```

---

## The Story

If you have ever built a USSD service in Africa, you know the workflow.

You write your code. You deploy to staging. You pick up a phone, dial `*123#`, and start tapping through menus. You find a bug on turn four. You fix it, redeploy, pick up the phone again. Your QA tester does the same thing, manually, every cycle. UAT sign-off means someone sitting there with a handset walking through every path in the flow, writing notes in a notebook or a spreadsheet, praying the session does not time out while they are switching windows.

There is no record of what was actually sent over the wire. There is no log of the raw HTTP exchange. When something breaks in production you have no way to replay what happened. When the gateway returns an unexpected response you find out by reading a complaint ticket, not a stack trace.

It is a painful, slow, error-prone way to test software that millions of people depend on for their money, their airtime, and their access to services.

That frustration is what built this tool.

The slow UAT cycles. The need to test offline before hitting a live gateway and burning real transactions. The sessions that broke mid-flow with no record of why. The logs that did not exist. All of it, accumulated over enough projects, until building a proper simulator was the only reasonable response.

`ussd-simulator` is not a proxy. It is not a mock server your service calls into. It is a **handset simulator** — it sits on your side of the conversation, drives sessions turn by turn, records everything, and gets out of the way. You configure your service URL, press `D` to dial, type your menu selections, and watch both the phone screen and the raw event log update in real time. When you are done you press `S` and get a timestamped JSONL log and a human-readable transcript, named with a unique session key, ready to attach to a bug report or hand to a QA lead for sign-off.

The mock adapter means you can build and validate your entire flow before the service exists. The HTTP adapters mean you can point it at a real gateway the moment it is ready. The error panel means when something goes wrong — a timeout, a bad URL, a 500, an invalid routing — you see exactly what happened and when, without digging through server logs.

Built in Rust, with `ratatui` for the terminal interface. Built phase by phase, one module at a time, compiled and tested at every step. Written for anyone who builds USSD services and wants a better way to test them.

---

## Features

- **Interactive TUI** — three-pane terminal UI: session info, phone screen, event log
- **Mock adapter** — define your entire flow in YAML and test completely offline
- **HTTP adapters** — Africa's Talking (form POST), Custom POST JSON, Custom GET
- **Configurable field mapping** — works with any USSD gateway regardless of field name conventions
- **Unique session keys** — every session gets a `SIM-{date}-{msisdn_tail}-{random}` identifier
- **Dual logging** — JSONL (machine-readable) + TXT transcript (human-readable) per session
- **Error panel** — timestamped error log accessible with `E`, never silently discards failures
- **Dynamic config picker** — drop any `.yaml` into `config/` and pick it interactively at startup
- **Session timer** — live elapsed time and timeout countdown in the info pane
- **Full turn recording** — raw request payload, raw response body, latency, HTTP status on every turn

---

## Installation

### Prerequisites

Rust 1.75 or newer. Install it with:

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source $HOME/.cargo/env
```

### Build

```bash
git clone <repo>
cd ussd-simulator

# Development build
cargo build

# Release — macOS M1 / Apple Silicon
cargo build --release --target aarch64-apple-darwin

# Release — macOS Intel
cargo build --release --target x86_64-apple-darwin

# Release — Linux x86_64
cargo build --release --target x86_64-unknown-linux-gnu

# Universal macOS binary (runs on both M1 and Intel)
cargo build --release --target aarch64-apple-darwin
cargo build --release --target x86_64-apple-darwin
lipo -create \
  target/aarch64-apple-darwin/release/ussd-simulator \
  target/x86_64-apple-darwin/release/ussd-simulator \
  -output ussd-simulator
```

### Run

```bash
# Auto-picks config from config/ directory
cargo run

# Load a specific config file directly
cargo run -- config/demo.yaml

# Release binary
./target/aarch64-apple-darwin/release/ussd-simulator
./target/aarch64-apple-darwin/release/ussd-simulator config/my_service.yaml
```

---

## Browser Build (WebAssembly)

The same engine also compiles to WebAssembly and runs entirely in a browser tab —
no server, no backend, nothing to install for the person using it. Point a QA lead
at a URL and they can design a flow and click through it.

> **For the people using it:** [`docs/USER_GUIDE.md`](docs/USER_GUIDE.md) — a
> plain-language walkthrough with no Rust, no build steps, and no jargon. Send that
> to testers and QA; the rest of this section is for whoever deploys it.

**Mock flows and real gateways both work.** Mock flows run offline in the tab. The
three HTTP adapters dial out over the browser's own `fetch`, using the same request
shapes the terminal build sends — so a session dialled in the browser is the same
session the TUI would have run. Configs move between the two as YAML.

```
browser: author flow ──Export YAML──> config/my_service.yaml
                                            │
                                            ├──> TUI, mock adapter: same flow, offline
                                            └──> TUI, HTTP adapter: real gateway
```

**The one catch is the browser's own rules, not the simulator's.** A page may only
call an endpoint that opts in with CORS headers, and an `https://` page may not call
`http://` at all. So dialling a real gateway from the browser needs one of:

- **the service sends CORS headers** — `Access-Control-Allow-Origin` for this
  origin, plus `Access-Control-Allow-Headers` if you set a custom header. Easiest
  when the service is yours and the environment is staging.
- **a same-origin proxy path** — put the gateway under the simulator's own origin
  and there is nothing to allow. `scripts/serve-web.py --proxy https://your-service`
  does this locally; [`deploy/nginx.conf`](deploy/nginx.conf) has a commented `/gw/`
  block for a deployment. The config's URL becomes a path: `/gw/ussd`.
- **the terminal build** — no such restrictions apply there.

When a request is refused the error panel says which of these is the likely cause;
the browser itself reports every one of them as an indistinguishable
`TypeError: Failed to fetch`.

### Build

```bash
rustup target add wasm32-unknown-unknown
cargo install wasm-pack

./scripts/build-web.sh          # release build into web/pkg
./scripts/build-web.sh --dev    # faster, larger, better panic messages
```

The docroot is `web/` — a directory of static files. To try it locally, see
[Running it locally](#running-it-locally) below.

### Deploy

Copy `web/` to an nginx docroot; see [`deploy/nginx.conf`](deploy/nginx.conf) for a
server block. Two things bite if you roll your own:

- **`.wasm` must be served as `application/wasm`** or the browser refuses to
  stream-compile it.
- **The CSP must include `'wasm-unsafe-eval'`.** A bare `default-src 'self'` blocks
  WebAssembly instantiation outright and you get only the boot error.

Bundle size is roughly 240 KB gzipped, all of it cacheable.

### What the browser build gives you

- **Live sessions against a real service** — pick an adapter other than `mock`,
  give it a URL, and Dial goes out over `fetch`. Turns show latency and HTTP
  status, requests are bounded by the config's timeout, and a slow or unreachable
  service is reported rather than left spinning.
- **Flow editor** — YAML for the `mock_flow` section, validated as you type:
  dangling option targets, unreachable nodes, and text missing the `CON `/`END `
  prefix. Dialling is blocked while the flow has errors.
- **Phone screen** — monospace handset with live `CON`/`END` badge, usable on a
  phone in portrait.
- **Event log** — turn by turn, with the raw request payload expandable per turn.
- **Error panel** — a rejected menu selection is reported, never silently dropped.
- **Config manager** — saved configs in `localStorage`, with YAML import/export.
  Exported YAML is the same document the TUI reads.
- **Log downloads** — `.jsonl` and `.txt`, byte-identical to what the TUI writes
  for the same session, with the same `SIM-…` filenames.

Config fields are split into **Simulation** (MSISDN, service code, timeout) and
**Target gateway** (adapter, URL, headers). Both groups are live, and both export to
YAML unchanged.

### Running it locally

```bash
./scripts/serve-web.py                                    # mock flows
./scripts/serve-web.py --proxy https://ussd.example.com   # + a real service on /gw/
```

The proxy is what makes a real service dialable from a browser that would otherwise
be stopped by CORS: everything under `/gw/` is forwarded to the upstream with the
method and body intact, so set the config's URL to `/gw/ussd`. Development only —
localhost, no auth, and whoever reaches it reaches the upstream.

`scripts/mock-gateway.py` is the other half: a throwaway USSD service that answers
all three adapter contracts on one URL and sends the CORS headers a browser needs,
for checking the wiring without arranging access to a real gateway.

```bash
./scripts/mock-gateway.py                # http://127.0.0.1:8788/ussd
./scripts/mock-gateway.py --delay 1.5    # slow, to see the pending state
```

Point any adapter at `http://127.0.0.1:8788/ussd` and dial. Adding `?delay=3` to
the URL slows one request, which is how to watch a timeout happen.

### Self-test

`web/_selftest.html` drives the real UI in an iframe — dial, send, invalid input,
flow validation, HTTP turns through all three adapters, request timeout, unreachable
endpoint, terminate — and prints a pass/fail list.

```bash
node scripts/run-selftest.mjs
```

That starts the static server and the mock gateway, drives headless Chrome over the
DevTools protocol, prints the list, and exits non-zero on any failure. To watch it
in a real browser instead, serve `web/` and open `_selftest.html`; the HTTP checks
skip themselves if the mock gateway is not running.

It is a development harness, not part of the app — `deploy/nginx.conf` denies
`/_*` so it stays inert even if the whole directory is copied to a docroot.

---

## Config Files

Place `.yaml` files in the `config/` directory next to your binary:

```
ussd-simulator          ← the binary
config/
  demo.yaml             ← offline mock demo, works with no network
  staging.yaml          ← points at your staging gateway
  production.yaml       ← points at your production gateway
logs/                   ← auto-created, one file pair per session
```

**Startup behaviour:**

| Situation | What happens |
|---|---|
| `./ussd-simulator config/x.yaml` | Loads that file directly, no picker |
| `config/` has 1 file | Loads it automatically |
| `config/` has 2+ files | Shows interactive picker — navigate with `↑↓`, select with `Enter` |
| `config/` empty or missing | Runs built-in SimBank demo |

### Full config reference

```yaml
name:         "My Service"          # displayed in the TUI header
msisdn:       "254712000000"        # the phone number being simulated
service_code: "*123#"               # the USSD code to dial
log_dir:      "logs"                # where session logs are written

transport:
  adapter:      mock                # mock | africas_talking | custom_post | custom_get
  url:          ~                   # required for all non-mock adapters
  timeout_secs: 30
  headers:                          # any extra HTTP headers your service needs
    Authorization: "Bearer token"
    X-Api-Key:     "your-key"
  fields:                           # map your gateway's exact field names
    session_id:   sessionId         # default: sessionId
    msisdn:       phoneNumber       # default: phoneNumber
    input:        text              # default: text
    service_code: serviceCode       # default: serviceCode
    response:     response          # which response field to read (custom_post / custom_get)

# Required when adapter: mock
mock_flow:
  entry: "main"
  nodes:
    main:
      text: "CON Welcome\n1. Check Balance\n0. Exit"
      options:
        "1": "balance"
        "0": "bye"
    balance:
      text: "CON Your balance is KES 1,200\n0. Back"
      options:
        "0": "main"
    bye:
      text: "END Thank you. Goodbye!"
      options: {}
```

> **Note on mock flow node text:** always include the `CON ` or `END ` prefix. This mirrors the real contract — your USSD service returns `CON` when the session continues and `END` when it terminates. The mock adapter honours the same convention.

### Adapter formats

| Adapter | How it sends | How it reads the response |
|---|---|---|
| `mock` | No network — walks the YAML flow | `CON`/`END` prefix in node text |
| `africas_talking` | POST form-encoded body | Plain text `CON …` / `END …` |
| `custom_post` | POST JSON body | Extracts `fields.response` from JSON, falls back to raw body |
| `custom_get` | GET with query params | Extracts `fields.response` from JSON, falls back to raw body |

---

## Key Bindings

| Key | Action |
|---|---|
| `D` | Dial a new session |
| `Enter` | Send current input |
| `T` | Terminate the active session |
| `S` | Save session log to `logs/` |
| `E` | Toggle the error log panel |
| `↑` `↓` | Scroll event log (or error panel when open) |
| `PgUp` `PgDn` | Scroll 5 lines at a time |
| `Q` / `Ctrl-C` | Quit |

---

## Session Logs

Every saved session writes two files to `logs/`, named with the unique session key:

```
logs/
  SIM-20240418-0000-a3f91c.jsonl   ← machine-readable
  SIM-20240418-0000-a3f91c.txt     ← human-readable
```

**JSONL** — one self-contained JSON object per turn. Easy to grep, pipe, or load into any analysis tool:

```json
{
  "session_key": "SIM-20240418-0000-a3f91c",
  "msisdn": "254712000000",
  "service_code": "*123#",
  "turn": 2,
  "direction": "SEND",
  "timestamp": "2024-04-18T14:32:05+03:00",
  "user_input": "1",
  "raw_request": { "sessionId": "SIM-...", "phoneNumber": "254712...", "text": "1" },
  "raw_response": "CON Account Services\n1. Balance\n2. Mini Statement",
  "display_text": "Account Services\n1. Balance\n2. Mini Statement",
  "response_type": "CON",
  "latency_ms": 142,
  "http_status": 200
}
```

**TXT** — readable transcript for QA sign-off, bug reports, or audit trails:

```
════════════════════════════════════════════════════
USSD SESSION TRANSCRIPT
════════════════════════════════════════════════════
Session Key  : SIM-20240418-0000-a3f91c
MSISDN       : 254712000000
Service Code : *123#
Status       : ENDED
Total Turns  : 5
Duration     : 12s
────────────────────────────────────────────────────

[Turn 1] 14:32:00  DIAL  →  *123#
  Request  : {"sessionId":"SIM-...","phoneNumber":"254712...","text":""}
  Response : [CON]
             Welcome to SimBank
             1. Account
             2. Transfer

[Turn 2] 14:32:05  SEND  →  "1"
  Request  : {"sessionId":"SIM-...","phoneNumber":"254712...","text":"1"}
  Response : [CON]
             Account Services
             1. Balance
             2. Mini Statement
             Latency: 142ms  HTTP: 200
...
════════════════════════════════════════════════════
```

---

## Error Handling

Errors are never silently dropped. Every failure — network timeout, unreachable URL, HTTP non-2xx, invalid config, bad routing — is:

1. Shown immediately in the status bar with a `⚠` prefix
2. Timestamped and added to the error log
3. Viewable at any time with the `E` key overlay

The left pane shows a live error count. When it turns red, press `E`.

---

## Project Structure

```
src/
  lib.rs                 crate root — shared core, target/feature gating
  bin/tui.rs             terminal frontend entry point
  platform.rs            per-target shims (Instant: std on native, web-time on wasm)
  config.rs              config types: SimConfig, TransportConfig, MockFlow, FieldMap
  config_picker.rs       startup picker — scans config/, interactive selector   [native]
  validate.rs            static flow checks: dangling targets, unreachable nodes
  web.rs                 wasm-bindgen boundary: Simulator + config helpers      [wasm]
  session/
    mod.rs               session state machine: Idle → Active → Ended / TimedOut / Error
    key.rs               session key generator: SIM-{date}-{msisdn_tail}-{hex}
    turn.rs              Turn struct + CON/END response parser
  adapter/
    mod.rs               UssdAdapter trait, AdapterRequest, AdapterResponse, into_turn()
    mock.rs              offline mock adapter — compiled for both targets
    africas_talking.rs   Africa's Talking POST form-encoded                     [native]
    custom_post.rs       custom POST JSON                                       [native]
    custom_get.rs        custom GET query params                                [native]
    web_http.rs          all three HTTP contracts over the browser's fetch      [wasm]
  log/
    mod.rs               module root — renderers are shared, LogStore is native
    jsonl.rs             JSONL renderer  → String / io::Write
    transcript.rs        transcript renderer → String / io::Write
    store.rs             LogStore — creates log dir, streams to files           [native]
  tui/
    mod.rs               terminal setup, render loop, keyboard handling         [native]
    app.rs               App state — session, input, errors, scroll             [native]
    ui.rs                ratatui layout: three panes + error panel overlay      [native]
web/                     browser frontend — this is the nginx docroot
  index.html             three-pane layout + strict CSP
  app.js                 DOM wiring only; all logic comes from the wasm module
  styles.css
  _selftest.html         iframe-driven UI regression harness (not deployed)
  pkg/                   wasm-pack output — generated, gitignored
deploy/
  nginx.conf             server block: wasm MIME, CSP, compression, caching
scripts/
  build-web.sh           wasm-pack wrapper + bundle size report
  serve-web.py           dev server for web/, with an optional /gw/ proxy
  mock-gateway.py        throwaway USSD service with CORS, for browser testing
  run-selftest.mjs       runs _selftest.html headless and reports pass/fail
config/
  demo.yaml              built-in mock demo (SimBank)
  at.yaml                Africa's Talking template
```

`[native]` marks modules excluded from the WebAssembly build. The split is by
target where it is genuinely a target concern (the `Instant` shim, `getrandom`)
and by the `native` Cargo feature where it needs to gate the binary — so
`cargo build` and `wasm-pack build` each pull only what they can compile.

---

## Contributing

This project was built to scratch a real itch. If you are building USSD services and have hit a wall this tool does not cover — a new adapter format, a different gateway convention, a flow validation feature — open an issue or send a pull request. The adapter trait is designed to be extended and the session engine is deliberately decoupled from transport.

---

## License

MIT
