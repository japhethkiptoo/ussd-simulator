# Plan: `ussd-simulator` in the browser via WebAssembly

**Status: built.** Phases 0–4 are implemented on branch `wasm-web`. Verification:

| Check | Result |
|---|---|
| `cargo test` (native) | 33 passed — 8 of them new flow-validation tests |
| `cargo build` (native TUI) | builds; binary and CLI arg handling unchanged |
| `cargo build --lib --target wasm32-unknown-unknown --no-default-features` | clean, no warnings |
| wasm boundary, real runtime (Node) | 45/45 checks — see the smoke test in §5 Phase 2 notes |
| Browser UI, real runtime (headless Chrome) | 26/26 checks via `web/_selftest.html` |
| Release bundle | 573 KB wasm → **227 KB gzipped**; ~240 KB total |

Phase 5 (share-a-flow via URL fragment, replayable input sequences, visual flow
graph) is untouched and remains optional.

One thing found during the build that the plan did not anticipate — see §4.

**Decisions made:**

| Decision | Choice |
|---|---|
| Approach | Compile the core to WebAssembly, run entirely client-side |
| Scope | **Mock flows only** — no network calls from the browser |
| Hosting | Static files on internal nginx, our own network |
| Config storage | `localStorage`, with YAML export/import |

---

## 1. What this becomes — and what it doesn't replace

Mock-only is not a crippled version of the TUI. It is a **different tool with a different job**, and
worth naming as such: it is where you *design and validate a USSD flow before the service exists*.
Author a flow, walk every branch in a phone mockup, export the transcript for review, export the
YAML for the backend team.

The natural workflow that falls out of it:

```
browser: author flow ──export YAML──> config/my_service.yaml
                                            │
                                            ├──> TUI, mock adapter: same flow, offline
                                            └──> TUI, HTTP adapter: real gateway, flow as reference
```

**The TUI remains the tool for testing real gateways.** Nothing in this plan lets a browser reach
`omk.ussd.wizglobal.co.ke` or `localhost:6001` — that stays a terminal job (or a future relay, if
you ever want it). Worth stating plainly so nobody expects the web app to replace the binary for
live gateway work.

---

## 2. Why WASM rather than just rewriting the mock in JavaScript

Fair question, since `src/adapter/mock.rs` is only 88 lines of flow-walking that any JS dev could
reproduce in an afternoon. The answer is **single source of truth**:

- `parse_response()` — the CON/END contract parser
- `Session` — the `Idle → Active → Ended/TimedOut/Error` state machine and inactivity clock
- `key.rs` — the `SIM-{date}-{msisdn_tail}-{hex}` generator
- `jsonl.rs` / `transcript.rs` — the log formats

A JS reimplementation means two copies of all four, which *will* drift. Then a flow that passes in
the browser behaves differently in the TUI, and you stop trusting both. Compiling the real code to
WASM means the browser and the terminal run byte-identical logic and produce byte-identical
transcripts. That's the whole argument, and it's a good one.

---

## 3. What compiles, what gets excluded

| Module | WASM? | Notes |
|---|---|---|
| `session/mod.rs`, `turn.rs`, `key.rs` | ✅ | Needs the `Instant` shim (§4) |
| `adapter/mod.rs`, `adapter/mock.rs` | ✅ | Pure computation, no I/O |
| `config.rs` | ⚠️ | Types are fine; `SimConfig::from_file` (`:174`) uses `std::fs` — gate it out |
| `log/jsonl.rs`, `log/transcript.rs` | ⚠️ | Need to render to `String` instead of writing files (Phase 1) |
| `log/mod.rs` (`LogStore`) | ❌ | `fs::create_dir_all`, native-only |
| `adapter/africas_talking.rs`, `custom_post.rs`, `custom_get.rs` | ❌ | `reqwest::blocking` does not compile to wasm32 |
| `config_picker.rs` | ❌ | `std::fs` + TTY interaction |
| `tui/` | ❌ | ratatui + crossterm |

So `reqwest`, `ratatui`, and `crossterm` become **optional** dependencies behind a `native` feature,
with the wasm build selecting neither.

---

## 4. The three real porting gotchas

Verified against the current lockfile and toolchain, not assumed:

1. **`std::time::Instant` panics on `wasm32-unknown-unknown`** at runtime — there is no clock. 18
   uses across 6 files. Fix: the `web-time` crate is a drop-in replacement; alias the import per
   target (`web_time::Instant` on wasm, `std::time::Instant` on native) so call sites don't change.

2. **`getrandom` needs its `js` feature.** `rand 0.8.5` pulls `getrandom 0.2.17`, which **fails at
   compile time** on wasm32-unknown-unknown with "the wasm*-unknown-unknown targets are not
   supported by default" unless you add `getrandom = { version = "0.2", features = ["js"] }`. This
   one is a hard stop, not a warning — worth doing first to prove the build.

3. **CSP must allow WASM.** A naive `default-src 'self'` **blocks WebAssembly instantiation
   entirely**. You need `script-src 'self' 'wasm-unsafe-eval'`. Easy to lose an hour to.

A fourth, found only at runtime and worth recording because no compiler catches it:

4. **`serde-wasm-bindgen` maps Rust `HashMap` to a JS `Map`, not a plain object.**
   `mock_flow.nodes` and `transport.headers` are `HashMap`s, so they crossed the
   boundary as `Map`s — which `JSON.stringify` turns into `{}`. Every flow node was
   silently dropped on the way into `localStorage`, and the only symptom was
   "mock_flow.nodes is empty" from a config that plainly had nodes. Fixed by
   serialising through `Serializer::new().serialize_maps_as_objects(true)`, which
   also makes the JS object shape match the YAML document exactly. This is the
   reason the Phase 2 exit criterion became a *runtime* smoke test rather than a
   successful compile.

Two things that are *already fine* and need no work:

- **`chrono::Local::now()` works as-is.** chrono 0.4.34's `wasmbind` default feature is active —
  confirmed by `js-sys` and `wasm-bindgen` appearing in its lockfile dependency list. No shim.
- **`serde_yaml` compiles to wasm** (pure Rust), so YAML editing and export work in-browser.

Toolchain status: `wasm32-unknown-unknown` target and `wasm-pack` are both already installed.
No threads needed, so no `SharedArrayBuffer` and no COOP/COEP headers.

---

## 5. Phases

### Phase 0 — lib/bin split and feature gating
- `src/lib.rs` exposing `config`, `session`, `adapter`, `log`; TUI moves to `src/bin/tui.rs`.
- Cargo features: `native` (default: reqwest + ratatui + crossterm + the HTTP adapters + `LogStore`)
  and `wasm`.
- Add the `Instant` alias and the `getrandom/js` dependency.
- **Exit criterion:** `cargo build --target wasm32-unknown-unknown --no-default-features --features wasm`
  succeeds, and `cargo test` still passes on native. Prove the target compiles before building
  anything on top of it.

### Phase 1 — Logging renders to strings
`jsonl::write` and `transcript::write` currently take a path. Refactor both to produce a `String`,
with the native file-writing path becoming a thin wrapper. Same change as the earlier axum plan
needed, and it makes both writers unit-testable, which they currently aren't.

### Phase 2 — The `wasm-bindgen` boundary
One exported struct wrapping session + mock adapter + error list. Roughly:

| Export | Returns |
|---|---|
| `Simulator::new(config_json)` | Validates a `SimConfig`, errors on missing/invalid `mock_flow` |
| `.dial()` | First screen + turn record |
| `.send(input)` | Next screen + turn record |
| `.terminate()` | — |
| `.state()` | Status, turn count, elapsed, time-left |
| `.log_jsonl()` / `.log_transcript()` | The exact bytes the TUI writes |

`Turn` already derives `Serialize`, so `serde-wasm-bindgen` carries the structs across the boundary
with no hand-written marshalling. Build with `wasm-pack build --target web`.

### Phase 3 — Browser UI
Plain HTML/CSS/JS calling the WASM exports. **Not** a Rust UI framework (leptos/yew/dioxus) — the UI
is three panes and a form; a framework would multiply compile time and `.wasm` size for no benefit,
and keeping the Rust side to a narrow exported API is easier to reason about.

- **Flow editor** — the centrepiece, given mock-only scope. YAML textarea with live validation
  (parse errors surfaced from `serde_yaml` via the WASM boundary), plus unreachable-node and
  dangling-option-target warnings. This is a feature the TUI doesn't have and the browser is a
  better host for.
- **Phone screen** — monospace, fixed-width, input box, send button. Usable on a phone in portrait.
- **Event log** — live turn-by-turn, mirroring the TUI's right pane.
- **Error panel** — collapsible, same "never silently drop a failure" behaviour.
- **Config manager** — CRUD over `SimConfig`-shaped objects in `localStorage`, keyed by name, with
  YAML export/import. Export produces a file that drops straight into `config/` for the TUI.
- **Log download** — `Blob` + `URL.createObjectURL`, filenames matching the TUI's
  `SIM-{date}-{msisdn_tail}-{hex}.{jsonl,txt}`.

Keep the session inactivity timeout — it mirrors real gateway behaviour and lets you test that a
flow handles expiry. `check_timeout()` is already lazy (checked on send), so it needs only a
`setInterval` to tick the countdown display.

### Phase 4 — nginx packaging
- `wasm-pack build --target web --release` → static bundle → internal nginx docroot.
- **`application/wasm` MIME type** — required for `instantiateStreaming`; present in modern nginx
  `mime.types` but missing on older builds, so verify rather than assume.
- Brotli/gzip on `.wasm` (they compress roughly 3–4×).
- Cache headers: hashed asset filenames `immutable`, `index.html` `no-cache`.
- CSP header including `'wasm-unsafe-eval'` (§4).
- Consider `wasm-opt -Oz` and `--release` with `opt-level="z"` + LTO to keep the bundle small.

### Phase 5 — Later, if wanted
Share-a-flow via URL fragment (compress + base64 the YAML into `#…`) — with no server, that and
file export are the only sharing mechanisms, since `localStorage` is per-browser. Also: saved input
sequences replayed as regression tests over a flow, and a visual flow graph.

---

## 6. Security — what's left of it

Mock-only plus no server dissolves nearly all of the earlier plan's concerns. There is no SSRF
surface (nothing to relay through), no auth requirement (nothing privileged to reach), no
credentials in `localStorage` (mock configs have no URL or headers), no `log_dir` path traversal,
no timeout clamping, no session-registry exhaustion. Transcripts never leave the user's machine
unless they choose to download them.

Two things still worth doing:

- **Render flow text as text, never HTML.** Mock flow node text is user-authored and, once flows are
  shareable by file or URL, potentially authored by someone else. Keep it out of `innerHTML`.
- **Strict CSP** — `default-src 'self'; script-src 'self' 'wasm-unsafe-eval'`, no CDN, no
  third-party JS. Ship every asset from our own nginx.

---

## 7. Effort

| Phase | Estimate |
|---|---|
| 0 — lib split, feature gating, prove wasm build | 3–4 h |
| 1 — logging to strings | 2–3 h |
| 2 — wasm-bindgen boundary | 0.5–1 day |
| 3 — browser UI (editor is the bulk) | 1.5–2 days |
| 4 — nginx packaging | 2–3 h |

**~3–4 days.** Cheaper than the axum plan, and Phase 0 alone is a meaningful checkpoint: it proves
the core compiles to wasm32 before any UI work is committed to.

---

## 8. Open questions

1. **Is the flow editor in scope for v1, or does it just load exported YAML?** It's the largest
   single piece of Phase 3 and the main thing separating "useful" from "demo".
2. **Should the TUI gain a `--flow-only` validation mode** so CI can check exported flows? Cheap
   once Phase 1 lands.
3. **Does the team want flows version-controlled** in `config/`, or is `localStorage` plus ad-hoc
   export enough? Affects whether export format stability matters.

---

## 9. Unrelated housekeeping spotted along the way

`config/omk.yaml` is tracked in the repo, which is publicly readable on GitHub. The token in it is a
placeholder (`Bearer your-token`), so nothing is leaked, but it does publish an internal hostname and
a real-looking MSISDN. `logs/` is correctly gitignored, which matters more — the 11 local transcripts
contain real session data. Consider keeping only sanitized templates in `config/` and gitignoring
real ones, as `config/omk local.yaml` already is.
