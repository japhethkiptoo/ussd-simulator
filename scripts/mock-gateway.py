#!/usr/bin/env python3
"""A throwaway USSD service, for testing the HTTP adapters from the browser.

The browser's HTTP adapters can only reach an endpoint that opts in with CORS
headers, which most real gateways do not. This is something to point them at
while checking the wiring works — it speaks all three adapter contracts on one
URL and answers every preflight.

    ./scripts/mock-gateway.py                 # http://127.0.0.1:8788/ussd
    ./scripts/mock-gateway.py --delay 1.5     # pretend the service is slow
    ./scripts/mock-gateway.py --port 9000

A `?delay=N` on the URL slows one request only — set it above the config's timeout
to watch the simulator give up.

Then in the simulator, under Target gateway:

    adapter  africas_talking   →  plain text  "CON ..." / "END ..."
    adapter  custom_post       →  JSON        {"response": "CON ..."}
    adapter  custom_get        →  JSON        {"response": "CON ..."}
    url      http://127.0.0.1:8788/ussd

The shape of the reply follows the request: a form POST gets text back, a JSON
POST or a GET gets JSON. Session state lives in memory and is keyed by sessionId,
so `text_mode` can be either `chained` or `latest`.

Not a fixture for automated tests and not hardened for anything — it binds to
localhost, keeps state in a dict, and forgets everything when you stop it.
"""

from __future__ import annotations

import argparse
import json
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlparse

# sessionId → the node the session is sitting on
SESSIONS: dict[str, str] = {}

MENU = "CON Test gateway\n1. Balance\n2. Echo\n0. Exit"


def advance(session_id: str, user_input: str) -> str:
    """Walk one turn of a small flow. Returns the full CON/END response."""
    node = SESSIONS.get(session_id, "start")

    # First turn of a session — the dial itself carries no input.
    if node == "start" or user_input == "":
        SESSIONS[session_id] = "menu"
        return MENU

    if node == "echo":
        SESSIONS.pop(session_id, None)
        return f"END You typed: {user_input}"

    if user_input == "1":
        SESSIONS.pop(session_id, None)
        return "END Balance: KES 1,234.00"
    if user_input == "2":
        SESSIONS[session_id] = "echo"
        return "CON Type anything:"
    if user_input == "0":
        SESSIONS.pop(session_id, None)
        return "END Goodbye."

    return f"CON '{user_input}' is not on the menu.\n\n{MENU[4:]}"


def current_input(text: str) -> str:
    """The latest selection, whether `text` is chained (`1*2*3`) or just `3`."""
    return text.rsplit("*", 1)[-1] if text else ""


class Handler(BaseHTTPRequestHandler):
    server_version = "mock-ussd/1.0"
    delay = 0.0

    # ── CORS ──────────────────────────────────────────────────────────────────
    #
    # A custom header (or a JSON content type) makes the request "non-simple", so
    # the browser sends an OPTIONS preflight first and refuses to send the real
    # request unless it is answered. Allowing everything is the point here.

    def send_cors(self) -> None:
        self.send_header("Access-Control-Allow-Origin", "*")
        self.send_header("Access-Control-Allow-Methods", "GET, POST, OPTIONS")
        self.send_header("Access-Control-Allow-Headers", "*")
        self.send_header("Access-Control-Max-Age", "600")

    def do_OPTIONS(self) -> None:  # noqa: N802 — BaseHTTPRequestHandler's naming
        self.send_response(204)
        self.send_cors()
        self.end_headers()

    # ── Routes ────────────────────────────────────────────────────────────────

    def do_GET(self) -> None:  # noqa: N802
        path = urlparse(self.path).path

        if path == "/health":
            return self.reply(200, "text/plain; charset=utf-8", "ok")

        if path != "/ussd":
            return self.reply(404, "text/plain; charset=utf-8", "not found")

        fields = flatten(parse_qs(urlparse(self.path).query))
        # A GET has no content type to read the caller's preference from; the
        # custom_get adapter accepts either, and JSON exercises field mapping.
        self.respond(fields, as_json=True)

    def do_POST(self) -> None:  # noqa: N802
        if urlparse(self.path).path != "/ussd":
            return self.reply(404, "text/plain; charset=utf-8", "not found")

        length = int(self.headers.get("Content-Length") or 0)
        body = self.rfile.read(length).decode("utf-8", "replace")
        content_type = (self.headers.get("Content-Type") or "").lower()

        if "json" in content_type:
            try:
                fields = {k: str(v) for k, v in json.loads(body or "{}").items()}
            except json.JSONDecodeError as e:
                return self.reply(400, "text/plain; charset=utf-8", f"bad JSON: {e}")
            self.respond(fields, as_json=True)
        else:
            self.respond(flatten(parse_qs(body)), as_json=False)

    # ── Replying ──────────────────────────────────────────────────────────────

    def respond(self, fields: dict[str, str], *, as_json: bool) -> None:
        session_id = fields.get("sessionId", "no-session")
        text = fields.get("text", "")

        # `?delay=2` on the URL overrides --delay for one request, which is how to
        # provoke the simulator's request timeout without a slow server.
        query = flatten(parse_qs(urlparse(self.path).query))
        try:
            delay = float(query.get("delay", self.delay))
        except ValueError:
            delay = self.delay

        if delay:
            time.sleep(delay)

        response = advance(session_id, current_input(text))

        print(
            f"  {session_id}  text={text!r}  ->  {response.splitlines()[0]!r}",
            flush=True,
        )

        if as_json:
            self.reply(200, "application/json", json.dumps({"response": response}))
        else:
            self.reply(200, "text/plain; charset=utf-8", response)

    def reply(self, status: int, content_type: str, body: str) -> None:
        payload = body.encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(payload)))
        self.send_cors()
        self.end_headers()
        self.wfile.write(payload)

    def log_message(self, fmt: str, *args) -> None:
        # The per-turn line in respond() is the useful one; drop the access log.
        pass


def flatten(parsed: dict[str, list[str]]) -> dict[str, str]:
    return {key: values[0] for key, values in parsed.items() if values}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=8788)
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument(
        "--delay",
        type=float,
        default=0.0,
        help="seconds to wait before replying, to see the pending state",
    )
    args = parser.parse_args()

    Handler.delay = args.delay

    server = ThreadingHTTPServer((args.host, args.port), Handler)
    print(f"mock USSD gateway on http://{args.host}:{args.port}/ussd  (Ctrl-C to stop)")
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        print()


if __name__ == "__main__":
    main()
