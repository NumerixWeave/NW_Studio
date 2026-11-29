#!/usr/bin/env python3
"""Hermetic stub for the READY handshake: binds 127.0.0.1:0 (``--port`` is
ignored), prints ``READY <port> <token>``, serves ``GET /api/healthz``.

``--echo-token <t>`` echoes a different token; ``--stderr-flood <N>`` writes N
stderr lines before READY.
"""

import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


def _parse_flag(argv, flag):
    for i, a in enumerate(argv):
        if a == flag and i + 1 < len(argv):
            return argv[i + 1]
    return None


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/api/healthz":
            body = b'{"ok": true}'
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
        else:
            self.send_response(404)
            self.end_headers()

    def log_message(self, *_args):  # silence the default access log
        pass


def main():
    argv = sys.argv[1:]
    requested_token = _parse_flag(argv, "--token") or ""
    echo_token = _parse_flag(argv, "--echo-token") or requested_token

    flood = _parse_flag(argv, "--stderr-flood")
    if flood:
        for i in range(int(flood)):
            sys.stderr.write(f"stub stderr noise line {i} padding padding\n")
        sys.stderr.flush()

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    port = server.server_address[1]

    sys.stdout.write(f"READY {port} {echo_token}\n")
    sys.stdout.flush()

    # Post-READY stdout for the parent's ring buffer.
    def chatter():
        for i in range(5):
            sys.stdout.write(f"stub log line {i}\n")
        sys.stdout.flush()

    threading.Thread(target=chatter, daemon=True).start()
    server.serve_forever()


if __name__ == "__main__":
    main()
