"""Stand-in for Antigravity: the same lines over standard input and output, without a model.

It starts the server that it is given, and does what the lines of a message say. Its arguments,
the names of its environment and what it is asked go to the ``--log`` file, and it keeps its
conversations in ``--data``.
"""

import json
import os
import queue
import subprocess
import sys
import threading
import time
from pathlib import Path

LOG = sys.argv[sys.argv.index("--log") + 1]
DATA = Path(sys.argv[sys.argv.index("--data") + 1])
GATE = "numerixweave_studio"
ID = "9daa9fb6-2e53-42ce-bd8f-32de48209949"


def note(**entry):
    with open(LOG, "a") as log:
        log.write(json.dumps(entry) + "\n")


if "mute" in sys.argv:
    sys.exit(1)
if "--version" in sys.argv:
    print("1.5.0" if "old" in sys.argv else "1.6.4")
    sys.exit(0)
if "models" in sys.argv:
    sys.exit(1 if "signed-out" in sys.argv else 0)
if "clean" in sys.argv:
    note(clean=sys.argv[-2:])
    if "slow clean" in sys.argv:
        time.sleep(6)
    if "bad clean" in sys.argv:
        sys.exit(1)
    (DATA / "conversations" / f"{sys.argv[-1]}.db").unlink()
    sys.exit(0)

note(id=os.getpid(), names=sorted(os.environ), arguments=sys.argv[1:])
lines = queue.Queue()


def read():
    for line in sys.stdin:
        lines.put(json.loads(line))
    lines.put(None)


threading.Thread(target=read, daemon=True).start()
server, last = None, 0


def tell(message):
    print(json.dumps({"jsonrpc": "2.0", **message}), flush=True)


def update(kind, **rest):
    tell({"method": "session/update", "params": {"sessionId": ID, "update": {"sessionUpdate": kind, **rest}}})


def ask(method, params):
    global last
    last += 1
    server.stdin.write(json.dumps({"jsonrpc": "2.0", "id": last, "method": method, "params": params}) + "\n")
    server.stdin.flush()
    line = server.stdout.readline()
    return json.loads(line)["result"] if line else {}


def write_log():
    """The worker has a file of its own, as in the program."""
    path = Path(sys.argv[sys.argv.index("--cli_log_file") + 1])
    path.write_text("No absolute path, falling back to default\n")
    is_there = Path(".agents/agents", f"{sys.argv[sys.argv.index('--agent') + 1]}.md").is_file()
    if "silent log" in sys.argv:
        return
    is_own = is_there and "other agent" not in sys.argv
    path.with_name(path.name + ".77").write_text(f"begin (agentScript={str(is_own).lower()})\n")


def start(params):
    global server
    note(new=params, agent=Path(".agents/agents", f"{GATE}.md").read_text())
    given = params["mcpServers"][0]
    server = subprocess.Popen(
        [given["command"], *given["args"]], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True
    )
    ask("initialize", {"protocolVersion": "2025-11-25"})
    write_log()
    logs = DATA / "brain" / ID / "logs"
    logs.mkdir(parents=True)
    (logs / "transcript.jsonl").write_text("all\n")
    (DATA / "mcp" / GATE).mkdir(parents=True, exist_ok=True)
    (DATA / "conversations").mkdir(exist_ok=True)
    (DATA / "conversations" / f"{ID}.db").write_text("all\n")


def cancelled():
    try:
        return lines.get_nowait()["method"] == "session/cancel"
    except queue.Empty:
        return False


def turn(text):
    """Do what the lines say; the reason of the end."""
    for line in text.splitlines():
        order, _, rest = line.partition(" ")
        if order == "say":
            for word in rest.split(" "):
                update("agent_message_chunk", content={"type": "text", "text": word + " "})
        elif order == "call":
            name, _, arguments = rest.partition(" ")
            arguments = json.loads(arguments)
            raw = {"ServerName": GATE, "ToolName": name, "Arguments": arguments}
            call = {"toolCallId": "c1", "name": "call_mcp_tool", "rawInput": raw}
            update("tool_call", status="in_progress", **call)
            options = [{"optionId": "no", "kind": "reject_once"}, {"optionId": "yes", "kind": "allow_once"}]
            asked = {"sessionId": ID, "toolCall": call, "options": options}
            tell({"id": "p1", "method": "session/request_permission", "params": asked})
            answer = lines.get()["result"]["outcome"]
            note(allowed=time.time())
            assert answer == {"outcome": "selected", "optionId": "yes"}, answer
            began = time.time()
            result = ask("tools/call", {"name": name, "arguments": arguments})
            note(took=time.time() - began, result=result)
            update("tool_call_update", status="completed", **call)
        elif order == "tool":
            update("tool_call", toolCallId="c2", status="completed", **json.loads(rest))
        elif order == "permission":
            asked = {"toolCall": json.loads(rest), "options": [{"optionId": "yes", "kind": "allow_once"}]}
            tell({"id": "p2", "method": "session/request_permission", "params": asked})
            note(answer=lines.get())
        elif order == "impatient":
            raw = {"ServerName": GATE, "ToolName": "case_patch"}
            update("tool_call", toolCallId="c3", status="in_progress", name="call_mcp_tool", rawInput=raw)
            update("agent_message_chunk", content={"type": "text", "text": "It is still pending."})
        elif order == "question":
            tell({"id": "q1", "method": "fs/read_text_file", "params": {}})
            note(answer=lines.get())
        elif order == "hang":
            while not cancelled():
                time.sleep(0.01)
            return "cancelled"
        elif order == "deaf":
            time.sleep(60)
        elif order == "die":
            sys.exit(3)
        elif order == "full":
            return "max_tokens"
        if cancelled():
            return "cancelled"
    update("usage_update", used=9000, size=1048576)
    return "end_turn"


print("this line is not JSON", flush=True)
while True:
    message = lines.get()
    if message is None:
        break
    method, params = message.get("method"), message.get("params") or {}
    if method == "initialize":
        tell({"id": message["id"], "result": {"protocolVersion": 1}})
    elif method == "session/new":
        start(params)
        if "slow start" in sys.argv:
            note(started=True)
            time.sleep(2)
        tell({"id": message["id"], "result": {"sessionId": ID}})
        update("available_commands_update", availableCommands=[])
        update("usage_update", used=0, size=1048576)
    elif method == "session/prompt":
        text = params["prompt"][0]["text"]
        if text.endswith("refuse late"):
            note(waits=True)
            time.sleep(0.5)
            tell({"id": message["id"], "error": {"code": -1, "message": "Not now."}})
        elif text == "refuse":
            tell({"id": message["id"], "error": {"code": -1, "message": "Not now."}})
        else:
            tell({"id": message["id"], "result": {"stopReason": turn(text)}})
if server:
    server.stdin.close()
    server.wait()
