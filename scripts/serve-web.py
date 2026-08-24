#!/usr/bin/env python3
"""Serve web/ for local use, optionally proxying a gateway onto this origin.

Plain static serving is all the mock adapter needs:

    ./scripts/serve-web.py                    # http://127.0.0.1:8787

The HTTP adapters are the reason for the rest of this file. A browser refuses a
cross-origin request unless the service opts in with Access-Control-Allow-Origin,
and most USSD services do not — they were written for a gateway calling them
server-to-server, where CORS does not exist. Proxying the service under this origin
removes the question: the request is same-origin, so there is no preflight and
nothing to allow.

    ./scripts/serve-web.py --proxy https://ussd.example.com

Then set the config's URL to a path instead of an address:

    url: /gw/ussd        →  proxied to https://ussd.example.com/ussd

Everything under /gw/ is forwarded, method and body intact. Requests are logged with
their status so a 404 from the service is distinguishable from one from this server.

For development only. It binds to localhost, has no auth, and anything that can
reach it can reach the upstream through it. In production the same job belongs to
nginx — see the /gw/ block in deploy/nginx.conf.
"""

from __future__ import annotations

import argparse
import urllib.error
import urllib.request
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

WEB_DIR = Path(__file__).resolve().parent.parent / "web"
PREFIX = "/gw/"

# Headers that belong to one connection and must not be forwarded, plus the ones
# that would describe the wrong origin upstream. Accept-Encoding is dropped so the
# body comes back uncompressed and can be relayed as-is.
SKIP_REQUEST_HEADERS = {
    "accept-encoding",
    "connection",
    "host",
    "keep-alive",
    "origin",
    "proxy-authenticate",
    "proxy-authorization",
    "referer",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
}

UPSTREAM = ""
TIMEOUT = 60.0


class Handler(SimpleHTTPRequestHandler):
    def __init__(self, *args, **kwargs):
        super().__init__(*args, directory=str(WEB_DIR), **kwargs)

    # ── Routing ───────────────────────────────────────────────────────────────

    def do_GET(self) -> None:  # noqa: N802 — BaseHTTPRequestHandler's naming
        if self.path.startswith(PREFIX):
            return self.proxy()
        super().do_GET()

    def do_HEAD(self) -> None:  # noqa: N802
        if self.path.startswith(PREFIX):
            return self.proxy()
        super().do_HEAD()

    def do_POST(self) -> None:  # noqa: N802
        if self.path.startswith(PREFIX):
            return self.proxy()
        self.send_error(501, "This server only accepts POST under /gw/")

    def do_OPTIONS(self) -> None:  # noqa: N802
        # Same-origin requests need no preflight, but a service may still be asked
        # for one if a config points straight at it; forward rather than guess.
        if self.path.startswith(PREFIX):
            return self.proxy()
        self.send_error(501, "This server only accepts OPTIONS under /gw/")

    # ── Proxying ──────────────────────────────────────────────────────────────

    def proxy(self) -> None:
        if not UPSTREAM:
            self.send_error(
                502,
                "No upstream configured — restart with --proxy https://your-service",
            )
            return

        target = UPSTREAM.rstrip("/") + "/" + self.path[len(PREFIX):]

        length = int(self.headers.get("Content-Length") or 0)
        body = self.rfile.read(length) if length else None

        headers = {
            name: value
            for name, value in self.headers.items()
            if name.lower() not in SKIP_REQUEST_HEADERS
        }

        request = urllib.request.Request(
            target, data=body, headers=headers, method=self.command
        )

        try:
            with urllib.request.urlopen(request, timeout=TIMEOUT) as response:
                self.relay(response.status, response.headers, response.read(), target)
        except urllib.error.HTTPError as e:
            # A 4xx/5xx from the service is an answer, not a proxy failure — the
            # simulator needs to see the real status.
            self.relay(e.code, e.headers, e.read(), target)
        except Exception as e:  # timeout, DNS, TLS, refused
            print(f"  {self.command} {target} -> proxy error: {e}", flush=True)
            self.send_error(504, f"Upstream request failed: {e}")

    def relay(self, status: int, headers, body: bytes, target: str) -> None:
        print(f"  {self.command} {target} -> {status} ({len(body)} bytes)", flush=True)

        self.send_response(status)
        content_type = headers.get("Content-Type")
        if content_type:
            self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)

    def end_headers(self) -> None:
        # A dev server handing back a cached app.js after a rebuild is nothing but
        # confusion. Proxied responses set their own Cache-Control in relay().
        if not self.path.startswith(PREFIX):
            self.send_header("Cache-Control", "no-store")
        super().end_headers()

    def log_message(self, fmt: str, *args) -> None:
        # Static requests are noise; proxied ones log themselves in relay().
        pass


def main() -> None:
    global UPSTREAM, TIMEOUT

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=8787)
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument(
        "--proxy",
        default="",
        metavar="URL",
        help="base URL to forward /gw/ to, e.g. https://ussd.example.com",
    )
    parser.add_argument("--timeout", type=float, default=60.0)
    args = parser.parse_args()

    if not WEB_DIR.joinpath("pkg", "ussd_simulator.js").exists():
        print("warning: web/pkg is missing — run ./scripts/build-web.sh first.")

    UPSTREAM = args.proxy
    TIMEOUT = args.timeout

    server = ThreadingHTTPServer((args.host, args.port), Handler)
    print(f"simulator on http://{args.host}:{args.port}  (Ctrl-C to stop)")
    if UPSTREAM:
        print(f"proxying  http://{args.host}:{args.port}/gw/…  ->  {UPSTREAM.rstrip('/')}/…")
        print("set the config's URL to /gw/ussd (or whatever path your service uses)")
    else:
        print("no --proxy given: mock flows only, or a service that sends CORS headers")

    try:
        server.serve_forever()
    except KeyboardInterrupt:
        print()


if __name__ == "__main__":
    main()
