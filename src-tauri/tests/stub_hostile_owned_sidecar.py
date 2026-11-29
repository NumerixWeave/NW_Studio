"""Hostile sidecar fixture with an exact separately grouped owner-pipe run."""

from __future__ import annotations

import argparse
import os
import select
import signal
import subprocess
import sys
import time
from pathlib import Path


def _forever() -> None:
    while True:
        time.sleep(0.05)


def _run(info_path: Path) -> None:
    signal.signal(signal.SIGTERM, signal.SIG_IGN)
    info_path.write_text(f"{os.getpid()} {os.getpgrp()}", encoding="utf-8")
    _forever()


def _guard(info_path: Path) -> None:
    if os.getpid() != os.getpgrp():
        raise RuntimeError("guard is not its own group leader")
    child = subprocess.Popen(
        [sys.executable, str(Path(__file__).resolve()), "run", str(info_path)],
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    while child.poll() is None:
        readable, _, _ = select.select([sys.stdin.fileno()], [], [], 0.05)
        if readable and not os.read(sys.stdin.fileno(), 1):
            os.killpg(os.getpgrp(), signal.SIGKILL)
    raise SystemExit(child.returncode)


def _sidecar(argv: list[str]) -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--port")
    parser.add_argument("--token", required=True)
    parser.add_argument("--owned-pid-file", type=Path, required=True)
    args = parser.parse_args(argv)

    guard = subprocess.Popen(
        [
            sys.executable,
            str(Path(__file__).resolve()),
            "guard",
            str(args.owned_pid_file),
        ],
        stdin=subprocess.PIPE,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        start_new_session=True,
    )
    deadline = time.monotonic() + 3
    while not args.owned_pid_file.exists():
        if guard.poll() is not None:
            raise RuntimeError("owned run guard exited before writing its PID")
        if time.monotonic() >= deadline:
            raise TimeoutError("owned run did not start")
        time.sleep(0.02)

    signal.signal(signal.SIGTERM, signal.SIG_IGN)
    print(f"READY 1 {args.token}", flush=True)
    _forever()


if __name__ == "__main__":
    if len(sys.argv) >= 2 and sys.argv[1] == "run":
        _run(Path(sys.argv[2]))
    elif len(sys.argv) >= 2 and sys.argv[1] == "guard":
        _guard(Path(sys.argv[2]))
    else:
        _sidecar(sys.argv[1:])
