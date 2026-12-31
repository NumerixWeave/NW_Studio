"""Stand-in for Codex: the same lines over standard input and output, without a model.

It starts the server that it is given, and does what the lines of a message say. Its arguments,
the names of its environment and what it is asked go to the ``--log`` file.
"""

import json
import os
import queue
import subprocess
import sys
import threading
import time

LOG = sys.argv[sys.argv.index("--log") + 1]


def note(**entry):
    with open(LOG, "a") as log:
        log.write(json.dumps(entry) + "\n")


if "mute" in sys.argv:
    sys.exit(1)
if "--version" in sys.argv:
    print("codex-cli 0.170.0" if "old" in sys.argv else "codex-cli 0.178.0")
    sys.exit(0)
if "login" in sys.argv:
    sys.exit(1 if "signed-out" in sys.argv else 0)
if "mcp" in sys.argv:
    print(json.dumps([{"name": "mail", "env": {"KEY": "secret"}}, {"name": "numerixweave"}]))
    sys.exit(0)
if "features" in sys.argv:
    print("new_thing   stable   true\nold_thing   removed   true\nquiet   under development   false")
    sys.exit(0)

note(id=os.getpid(), names=sorted(os.environ), arguments=sys.argv[3:])
lines = queue.Queue()


def read():
    for line in sys.stdin:
        lines.put(json.loads(line))
    lines.put(None)


threading.Thread(target=read, daemon=True).start()
GATE = "numerixweave_studio"
server, last, tools = None, 0, []


def tell(message):
    print(json.dumps(message), flush=True)


def event(method, **params):
    tell({"method": method, "params": params})


def ask(method, params):
    global last
    last += 1
    server.stdin.write(json.dumps({"jsonrpc": "2.0", "id": last, "method": method, "params": params}) + "\n")
    server.stdin.flush()
    line = server.stdout.readline()
    return json.loads(line)["result"] if line else {}


def start(params):
    """Refuses, as Codex does, to switch off a server without a command that comes with a plugin."""
    global server, tools
    servers = params["config"]["mcp_servers"]
    # One is in the list of servers, the other is not.
    for name in ["mail", "github"]:
        if "command" not in servers.get(name, {}):
            return {"error": {"code": -32600, "message": f"invalid transport\nin `mcp_servers.{name}`\n"}}
    note(thread=params)
    given = servers[GATE]
    server = subprocess.Popen(
        [given["command"], *given["args"]], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True
    )
    ask("initialize", {"protocolVersion": "2025-11-25"})
    tools = [tool["name"] for tool in ask("tools/list", {})["tools"]]
    sandbox = {"type": "dangerFullAccess" if "no sandbox" in sys.argv else "readOnly", "networkAccess": False}
    provider = "proxy" if "other provider" in sys.argv else params["modelProvider"]
    return {"result": {"thread": {"id": "t1"}, "sandbox": sandbox, "modelProvider": provider}}


def status():
    data = [{"name": "mail", "tools": {}}, {"name": GATE, "tools": {name: {} for name in tools}}]
    if "extra server" in sys.argv:
        data.append({"name": "codex_app", "tools": {"open": {}}})
    return {"result": {"data": data, "nextCursor": None}}


def interrupted():
    try:
        return lines.get_nowait()["method"] == "turn/interrupt"
    except queue.Empty:
        return False


def end(status, error=None):
    event("turn/completed", threadId="t1", turn={"id": "u1", "status": status, "error": error})


def turn(id, text):
    tell({"id": id, "result": {"turn": {"id": "u1"}}})
    event("item/started", item={"type": "userMessage"})
    for line in text.splitlines():
        order, _, rest = line.partition(" ")
        if order == "say":
            event("item/started", item={"type": "agentMessage"})
            for word in rest.split(" "):
                event("item/agentMessage/delta", delta=word + " ")
        elif order == "call":
            name, _, arguments = rest.partition(" ")
            event("item/started", item={"type": "mcpToolCall", "server": GATE, "tool": name, "id": "i1"})
            ask("tools/call", {"name": name, "arguments": json.loads(arguments)})
            event("item/completed", item={"type": "mcpToolCall", "id": "i1"})
        elif order == "impatient":
            event("item/started", item={"type": "mcpToolCall", "server": GATE, "tool": "case_patch", "id": "i2"})
            event("item/agentMessage/delta", delta="It is still pending.")
        elif order == "item":
            event("item/started", item=json.loads(rest))
        elif order == "done":
            event("item/completed", item=json.loads(rest))
        elif order == "question":
            tell({"id": "q1", "method": "item/tool/requestUserInput", "params": {}})
            note(answer=lines.get())
        elif order == "hang":
            while not interrupted():
                time.sleep(0.01)
            return end("interrupted")
        elif order == "deaf":
            time.sleep(60)
        elif order == "die":
            sys.exit(3)
        elif order == "limit":
            return end("failed", {"message": "You've hit your usage limit.", "codexErrorInfo": "usageLimitExceeded"})
        elif order == "full":
            return end("failed", {"message": "Too long.", "codexErrorInfo": "contextWindowExceeded"})
        if interrupted():
            return end("interrupted")
    usage = {"last": {"totalTokens": 9000}, "total": {"totalTokens": 50000}, "modelContextWindow": 258400}
    event("thread/tokenUsage/updated", threadId="t1", tokenUsage=usage)
    end("completed")


print("this line is not JSON", flush=True)
while True:
    message = lines.get()
    if message is None:
        break
    method, params = message.get("method"), message.get("params") or {}
    if method == "initialize":
        tell({"id": message["id"], "result": {}})
    elif method == "config/read":
        config = {"chatgpt_base_url": "https://chatgpt.com/backend-api/", "openai_base_url": None}
        if "other address" in sys.argv:
            config["openai_base_url"] = "https://proxy.invalid"
        tell({"id": message["id"], "result": {"config": config}})
    elif method == "thread/start":
        tell({"id": message["id"], **start(params)})
    elif method == "mcpServerStatus/list":
        tell({"id": message["id"], **status()})
    elif method == "turn/start":
        text = params["input"][0]["text"]
        if text.endswith("refuse late"):
            note(waits=True)
            time.sleep(0.5)
            tell({"id": message["id"], "error": {"code": -1, "message": "Not now."}})
        elif text == "refuse":
            tell({"id": message["id"], "error": {"code": -1, "message": "Not now."}})
        else:
            turn(message["id"], text)
