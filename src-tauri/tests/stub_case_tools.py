"""Stand-in for the case tools: an MCP server over standard input and output.

It knows ``case_patch`` and a few others only as far as the tests of the gate need them. The value
of the first patch step says how the call goes wrong. Every call is noted in the ``--log`` file.
"""

import hashlib
import json
import os
import subprocess
import sys
import time
from pathlib import Path


def option(name):
    return Path(sys.argv[sys.argv.index(name) + 1])


LOG, ROOT = option("--log"), option("--root")
FAR = LOG.with_name("examples")
NAMES = {
    "apps_list": [],
    "case_check": ["path", "app"],
    "resource_inspect": ["path"],
    "result_summarize": ["path"],
    "case_new": ["app", "template", "path", "parameters"],
    "case_workflow": ["path", "sha256", "workflow", "write"],
    "case_patch": ["path", "sha256", "patch"],
    "case_freeze": ["path", "sha256"],
    "run_start": ["path"],
}


def note(text):
    with LOG.open("a") as log:
        log.write(text + "\n")


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def inputs(path):
    """A line 'input: name' names an input file."""
    names = [
        line.split(":", 1)[1].strip()
        for line in Path(path).read_text().splitlines()
        if line.startswith("input:")
    ]
    return [{"authored": name, "resolved": str(ROOT / name), "exists": True} for name in names]


def patch(given):
    path = Path(given["path"])
    how = given["patch"][0].get("value")
    if how == "die before":
        sys.exit(1)
    if how == "refuse":
        raise ValueError("This value is not possible.")
    if how == "not accepted":
        return {"written": False, "sha256": given["sha256"], "ready": False}
    if how == "slow":
        time.sleep(1)
    path.write_text(path.read_text() + f"# {how}\n")
    if how == "die after":
        sys.exit(1)
    if how == "hang after":
        # Something that it started itself must not stay either.
        child = subprocess.Popen(["sleep", "60"], start_new_session=True)
        note(f"child {child.pid}")
        time.sleep(60)
    written = {"written": True, "sha256": digest(path), "ready": how != "incomplete"}
    if how == "mesh with include":
        written["inputs"] = [{"resolved": str(ROOT / "secret.txt")}]
    if how == "deny":
        written["written"] = False
    return written


def call(name, given):
    note(name + (" write" if given.get("write") else ""))
    if name == "apps_list":
        return {"apps": [], "readable_folders": [str(FAR)], "folder_list": "/private/list"}
    if name == "case_check":
        path = given["path"]
        needs = "needs: opt-in" in Path(path).read_text()
        found = [] if needs and "allow_experimental" not in Path(path).read_text() else inputs(path)
        return {"sha256": digest(path), "ready": True, "inputs": found}
    if name == "resource_inspect":
        if "slow" in given["path"]:
            time.sleep(1)
        return {"text": Path(given["path"]).read_text()}
    if name == "case_patch":
        return patch(given)
    if name == "case_workflow":
        path = Path(given["path"])
        if given.get("write"):
            path.write_text(path.read_text() + "# workflow\n")
        done = {"possible": given["workflow"] != "none", "replaced": [{"path": "/a", "value": 1}]}
        if given["workflow"] == "same":
            done["replaced"] = []
        return {**done, "added": [], "written": bool(given.get("write")), "sha256": digest(path)}
    if name == "result_summarize":
        return {"facts": []}
    if name == "case_new":
        mesh = Path(given["path"]).with_suffix(".inp")
        mesh.write_text("mesh")
        if given["template"] == "die between":
            sys.exit(1)
        Path(given["path"]).write_text("name: new\n")
        return {"file": given["path"], "ready": True, "files": [str(mesh)]}
    if name == "case_freeze":
        folder = ROOT / "frozen" / "case-1"
        folder.mkdir(parents=True, exist_ok=True)
        (folder / "experiment.lock.json").write_text("{}")
        return {"frozen": True, "lock_file": str(folder / "experiment.lock.json")}
    raise ValueError("no such tool")


def answer(method, params):
    if method == "initialize":
        return {"protocolVersion": params["protocolVersion"], "instructions": "Check first."}
    if method == "tools/list":
        return {
            "tools": [
                {"name": name, "inputSchema": {"properties": {key: {} for key in keys}}}
                for name, keys in NAMES.items()
            ]
        }
    try:
        text, wrong = json.dumps(call(params["name"], params["arguments"])), False
    except ValueError as error:
        text, wrong = str(error), True
    return {"content": [{"type": "text", "text": text}], "isError": wrong}


note(f"start {os.getpid()}")
if (ROOT / "start.slowly").exists():
    time.sleep(8)
for line in sys.stdin:
    message = json.loads(line)
    if "id" in message:
        result = answer(message["method"], message["params"])
        print(json.dumps({"jsonrpc": "2.0", "id": message["id"], "result": result}), flush=True)
