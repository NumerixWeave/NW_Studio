#!/usr/bin/env python3
"""Hermetic capability probe + READY/auth/health service for Rust tests."""

from __future__ import annotations

import json
import secrets
import os
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


def _flag(argv: list[str], name: str, default: str = "") -> str:
    try:
        return argv[argv.index(name) + 1]
    except (ValueError, IndexError):
        return default


def _version(major: int) -> dict[str, int]:
    return {"major": major, "minor": 0, "patch": 0}


def _probe(argv: list[str]) -> int:
    if "--simulate-missing-service" in argv:
        sys.stderr.write("No module named nw_capabilities\n")
        return 1

    classification = _flag(argv, "--classification", "ready")
    provided_major = 2 if classification == "incompatible_protocol" else 1
    missing = ["fastapi", "uvicorn"] if classification == "missing_server_dependency" else []
    providers: list[dict[str, object]] = []
    if classification == "ready":
        providers = [{"app_id": "mockapp", "classification": "available"}]
    elif classification == "broken_providers":
        providers = [{"app_id": "mockapp", "classification": "broken"}]

    provided = _version(provided_major)
    provided["minor"] = int(_flag(argv, "--probe-minor", "0"))
    document = {
        "classification": classification,
        "service": "NumerixWeave capability service",
        "service_version": "0.1.0",
        "protocol": {
            "provided": provided,
            "required": _version(1),
            "compatible": provided_major == 1,
        },
        "server_dependencies": {"fastapi": not missing, "uvicorn": not missing},
        "missing_server_dependencies": missing,
        "providers": providers,
    }
    sys.stdout.write(json.dumps(document, separators=(",", ":")) + "\n")
    sys.stdout.flush()
    return 0 if classification == "ready" else 1


def _serve(argv: list[str]) -> int:
    if "--token" in argv:
        sys.stderr.write("the token must not be on the command line\n")
        return 2
    token = secrets.token_urlsafe(24)
    exit_with_client = "--exit-on-stdin-eof" in argv
    if exit_with_client and _flag(argv, "--probe-minor", "0") == "0":
        sys.stderr.write("unrecognized arguments: --exit-on-stdin-eof\n")
        return 2
    readable = [argv[i + 1] for i, item in enumerate(argv) if item == "--allowed-root"]
    if readable and int(_flag(argv, "--probe-minor", "0")) < 4:
        sys.stderr.write("unrecognized arguments: --allowed-root\n")
        return 2
    if readable:
        with open("allowed-roots", "w", encoding="utf-8") as record:
            record.write("\n".join(readable))
    health_major = int(_flag(argv, "--health-major", "1"))
    health_minor = int(_flag(argv, "--health-minor", "0"))

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self) -> None:
            if self.path == "/api/healthz":
                protocol_version = _version(health_major)
                protocol_version["minor"] = health_minor
                body = json.dumps(
                    {
                        "status": "ok",
                        "service": "NumerixWeave capability service",
                        "protocol_version": protocol_version,
                    },
                    separators=(",", ":"),
                ).encode()
                self.send_response(200)
            elif self.path == "/api/system":
                if self.headers.get("X-Auth-Token") != token:
                    body = b'{"code":"unauthorized"}'
                    self.send_response(401)
                else:
                    body = b'{"status":"authenticated"}'
                    self.send_response(200)
            else:
                body = b'{"code":"not_found"}'
                self.send_response(404)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *_args: object) -> None:
            pass

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    port = int(server.server_address[1])
    with open(os.path.join(os.getcwd(), "capability-stub.pid"), "w", encoding="utf-8") as stream:
        stream.write(str(os.getpid()))
    if "--run-root" in argv:
        with open(os.path.join(os.getcwd(), "run-root"), "w", encoding="utf-8") as stream:
            stream.write(_flag(argv, "--run-root"))
    sys.stdout.write(f"READY {port} {token}\n")
    sys.stdout.flush()
    if exit_with_client:

        def stop_at_eof() -> None:
            sys.stdin.read()
            with open(os.path.join(os.getcwd(), "stdin-eof"), "w", encoding="utf-8"):
                pass
            server.shutdown()

        threading.Thread(target=stop_at_eof, daemon=True).start()
    server.serve_forever()
    return 0


def main() -> int:
    argv = sys.argv[1:]
    if "probe" in argv:
        return _probe(argv)
    return _serve(argv)


if __name__ == "__main__":
    raise SystemExit(main())
