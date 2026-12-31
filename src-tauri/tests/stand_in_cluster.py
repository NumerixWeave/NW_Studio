#!/usr/bin/env python3
"""Stand-in for a cluster program, as in docs/cluster-runner.md. It has no cluster and no network.

For the tests, and for trying the window by hand: choose this file under "Clusters" in the settings
of Studio, and an empty folder of your own to start in. A job waits 10 seconds and runs 30 seconds.
Its results are a copy of the folder ``results`` in the folder to start in, else two small files. The run
of a packed case gets a folder of its own, as NumerixWeave makes one.

Words in the file ``behaviour`` in that folder change what it does, at any time:

  quick, waiting, running, failing   how far each job is, or how it ends
  slow          every command takes a few seconds, and a fetch much longer
  hang          commands on the cluster never answer
  offline       the cluster does not answer
  forgotten     the scheduler does not know any job
  lost          a submission makes a job, but its first answer gets lost
  dropped       a submission breaks off before there is a job, the first time
  refused       the scheduler refuses each job
  spent         a submission makes a job, but the program loses the connection and says so
  found         the connection is back, so asking again finds that job
  unheard       a submission makes a job, but the answer of the scheduler does not arrive the first time
  full          a submission makes a job, but the disk of the notes is full the first time
  partial       the last of the named results is not there
  cut           a fetch leaves unfinished files in hidden folders
  older         no answer has the optional fields
  trims         paths of the plan come back without a slash at the end
  not-started   each job has ended with 78, and there are no results
  no-size       the optional command ``size`` is missing
  short         a fetch brings less than it says
  links         a fetch brings a link that leads out of the folder
  elsewhere     a fetch names another folder
  endless       a fetch brings more and more
  other         answers are about another job, cluster or request
  signs         names and logs hold characters that act on a screen
  hidden        the job file holds characters that cannot be seen
  bad-digest    the digest is no digest
  huge          answers never end
  noise         answers are no JSON
  version       answers have a later version
  liar          a failure is called a success
"""

import argparse
import hashlib
import json
import os
import signal
import sys
import time
from pathlib import Path

HERE = Path.cwd()
NOTES = HERE / "stand-in-jobs"
MARK = ".stand-in.json"
CUT = ".stand-in-partial"
FIELDS = {
    "small": {"time": "01:00:00", "cpus_per_task": 4, "gpus": 0, "memory": None, "partition": "short"},
    "large": {"time": "12:00:00", "cpus_per_task": 16, "gpus": 1, "memory": "64G", "partition": "gpu"},
}

try:
    WORDS = set((HERE / "behaviour").read_text().split())
except OSError:
    WORDS = set()


class Refused(Exception):
    def __init__(self, code, message, **fields):
        super().__init__(message)
        self.code, self.fields = code, fields


def optional(**fields):
    return {} if "older" in WORDS else fields


def say(ok, **fields):
    version = 2 if "version" in WORDS else 1
    if "noise" in WORDS:
        print("Welcome to the cluster!")
        print("some warning", file=sys.stderr)
    print(json.dumps({"schema_version": version, "ok": ok, **fields}), flush=True)


def note(name, value=None):
    """Read or write one of the notes on jobs."""
    path = NOTES / f"{name}.json"
    if value is None:
        return json.loads(path.read_text()) if path.exists() else None
    NOTES.mkdir(exist_ok=True)
    path.write_text(json.dumps(value))
    return value


def read_request(path):
    request = json.loads(Path(path).read_text())
    if request["target"] not in FIELDS:
        raise Refused("unknown_target", f"There is no cluster {request['target']!r}")
    for name in request["resources"]:
        if name not in FIELDS[request["target"]]:
            raise Refused("invalid_request", f"resources.{name} is not known")
    return request


def make_plan(request):
    folder = Path(request["folder"])
    files = sorted(p for p in folder.rglob("*") if p.is_file() and p.suffix != ".tmp")
    digest = hashlib.sha256(json.dumps(request, sort_keys=True).encode())
    for path in files:
        digest.update(str(path.relative_to(folder)).encode() + b"\0" + path.read_bytes())
    # As real programs do: what was not asked for follows from the settings, and from the partition.
    trial = {"time": "00:30:00"} if request["resources"].get("partition") == "trial" else {}
    resources = {**FIELDS[request["target"]], **trial, **request["resources"]}
    options = [f"#JOB --{k}={v}" for k, v in sorted(resources.items()) if v is not None]
    left = sorted(str(p.relative_to(folder)) for p in folder.rglob("*.tmp") if p.is_file())
    script = "\n".join(["#!/bin/bash", *options, "cd @RUN_FOLDER@", " ".join(request["command"])])
    if "hidden" in WORDS:
        script += "\n# all is well\r\u202erm -rf"
    return {
        "target": "elsewhere" if "other" in WORDS else request["target"],
        "name": request["name"],
        "run_folder": "~/runs/@RUN_ID@",
        "script": script,
        **optional(resources=resources),
        "sent": {
            "folder": str(folder) if "trims" in WORDS else request["folder"],
            "files": len(files),
            "bytes": sum(p.stat().st_size for p in files),
            "exclude": ["*.tmp"],
            **optional(left_out={"files": len(left), "entries": len(left), "names": left[:100]}),
        },
        "fetch": [path.removesuffix("/") if "trims" in WORDS else path for path in request["fetch"]],
        "digest": "--id" if "bad-digest" in WORDS else digest.hexdigest(),
    }


def on_cluster():
    if "hang" in WORDS:
        time.sleep(3600)
    if "slow" in WORDS:
        time.sleep(3)
    if "offline" in WORDS:
        raise Refused("cluster_error", "ssh: connect to host cluster port 22: No route to host")


def answer_of(job, repeated):
    fields = {k: job[k] for k in ("id", "job_id", "target", "run_folder", "submitted_at")}
    if "other" in WORDS:
        fields["target"] = "elsewhere"
    return {**fields, "repeated": repeated}


def submit(given):
    known = note(f"key-{given.id}")
    on_cluster()
    if known:
        if known["digest"] != given.digest:
            raise Refused("id_used", "This id belongs to another submission")
        if known.get("spent") and not WORDS & {"found", "unheard"}:
            raise Refused("submission_unknown", "The scheduler gave no job number")
        note(f"key-{given.id}", {**known, "spent": False})
        return answer_of(note(f"job-{known['job']}"), True)
    request = read_request(given.request)
    if make_plan(request)["digest"] != given.digest:
        raise Refused("digest_differs", "The request or its files changed; plan again")
    if "dropped" in WORDS and not note(f"dropped-{given.id}"):
        note(f"dropped-{given.id}", True)
        raise Refused("cluster_error", "The connection was closed")
    if "refused" in WORDS:
        raise Refused("refused", "sbatch: error: Invalid account\nBatch job submission failed")
    approval = Path(request["folder"], "approval.json")
    if approval.exists():
        (HERE / "approval-of-last-job.json").write_bytes(approval.read_bytes())
    with open(HERE / "submitted", "a") as log:
        log.write(f"{given.id}\n")
    now = time.time()
    number = 41 + len(list(NOTES.glob("job-*"))) if NOTES.exists() else 41
    name = f"{time.strftime('%Y%m%d-%H%M%S')}-{request['name']}-{given.id[:8]}"
    job = {
        "id": name,
        "job_id": str(number),
        "target": request["target"],
        "name": request["name"],
        "submitted_at": time.strftime("%Y-%m-%dT%H:%M:%S+00:00", time.gmtime(now)),
        "run_folder": f"/scratch/runs/{name}",
        "fetch": request["fetch"],
        "at": now,
    }
    note(f"job-{name}", job)
    note(f"key-{given.id}", {"digest": given.digest, "job": name, "spent": bool(WORDS & {"spent", "unheard"})})
    if "spent" in WORDS:
        raise Refused("submission_unknown", "The scheduler gave no job number")
    if "unheard" in WORDS:
        raise Refused("answer_lost", "ssh timed out\n  after 60 s\n")
    if "full" in WORDS:
        raise Refused("not_recorded", "No space left on device", job_id=str(number))
    if "lost" in WORDS:
        sys.exit(1)
    return answer_of(job, False)


def jobs(_):
    found = [json.loads(p.read_text()) for p in NOTES.glob("job-*.json")]
    found.sort(key=lambda job: -job["at"])
    keys = [json.loads(p.read_text()) for p in NOTES.glob("key-*.json")]
    unsure = {key["job"] for key in keys if key["spent"]}
    for one in found:
        is_unsure = one["id"] in unsure
        one["job_id"] = None if is_unsure else one["job_id"]
        one.update(optional(submission="unknown" if is_unsure else "submitted"))
    if "signs" in WORDS and found:
        found[0]["name"] = "\x1b[2Jcase\u202e\n"
        found += [{**found[0], "id": i} for i in ("../../etc", "-rf", "a b", found[0]["id"].upper())]
    return {"jobs": found}


def job(given):
    found = note(f"job-{given.id}")
    if not found:
        raise Refused("unknown_run", f"There is no run {given.id!r}")
    return found


def moment(seconds):
    return time.strftime("%Y-%m-%dT%H:%M:%S+00:00", time.gmtime(seconds))


def state(found):
    """Name of the state, the word of the scheduler, the exit code, start and end."""
    age = time.time() - found["at"]
    if found.get("cancelled"):
        return "cancelled", "CANCELLED", None, moment(found["at"] + 10), moment(found["cancelled"])
    if "not-started" in WORDS:
        return "failed", "FAILED", 78, moment(found["at"]), moment(found["at"])
    if "waiting" in WORDS or age < 10 and not WORDS & {"quick", "running", "failing"}:
        return "queued", "PENDING", None, None, None
    if "running" in WORDS or age < 40 and not WORDS & {"quick", "failing"}:
        return "running", "RUNNING", None, moment(found["at"] + 10), None
    ends = moment(found["at"] + 10), moment(found["at"] + 40)
    return ("failed", "FAILED", 3, *ends) if "failing" in WORDS else ("done", "COMPLETED", 0, *ends)


def status(given):
    found = job(given)
    on_cluster()
    names = ("state", "scheduler_state", "exit_code", "started_at", "ended_at")
    values = ("unknown", None, None, None, None) if "forgotten" in WORDS else state(found)
    asked = "another-job" if "other" in WORDS else given.id
    return {"id": asked, "job_id": found["job_id"], **dict(zip(names, values))}


def log(given):
    found = job(given)
    on_cluster()
    if state(found)[0] == "queued":
        return {"id": given.id, "exists": False, "text": ""}
    text = "no error\n" if given.errors else "".join(f"step {n}\n" for n in range(1, 40))
    if "signs" in WORDS:
        text = "\x1b[31mred\x1b[0m\x1b]0;title\x07 10 %\r20 %\r\nend\u202e\n"
    return {"id": "another-job" if "other" in WORDS else given.id, "exists": True, "text": text[-1_000_000:]}


def cancel(given):
    found = job(given)
    on_cluster()
    note(f"job-{given.id}", {**found, "cancelled": time.time()})
    return {"id": given.id, "requested": True}


def pieces(found):
    """The results as pairs of a path and its bytes."""
    first = Path((found["fetch"] or ["out"])[0])
    start = [(first / "started-1.json", b"{}\n")] if first.name == "runs" else []
    place = first / "run-1" if first.name == "runs" else first
    source = HERE / "results"
    if source.is_dir():
        files = [p for p in sorted(source.rglob("*")) if p.is_file()]
        return start + [(place / p.relative_to(source), p.read_bytes()) for p in files]
    return [*start, (place / "a.csv", b"step,force\n1,2.5\n"), (place / "deep/b.bin", bytes(100_000))]


def size(given):
    if "no-size" in WORDS:
        raise Refused("invalid_request", "No such command 'size'")
    found = job(given)
    on_cluster()
    files = pieces(found)
    gone = found["fetch"][-1:] if WORDS & {"partial", "not-started"} else []
    files = [] if "not-started" in WORDS else files
    return {
        "id": given.id,
        "files": len(files),
        "bytes": sum(len(data) for _, data in files),
        **optional(incomplete=gone),
    }


def fetch(given):
    found = job(given)
    on_cluster()
    if not found["fetch"]:
        raise Refused("nothing_to_fetch", "The request named no files")
    to = Path(given.to)
    mark = to / MARK
    if to.exists() or to.is_symlink():
        known = json.loads(mark.read_text()) if mark.exists() else {}
        if known.get("id") != given.id:
            raise Refused("folder_in_use", f"{to} is not from a fetch of this run")
        present = {str(p.relative_to(to)) for p in to.rglob("*") if p.is_file() and p.parent.name != CUT} - {MARK}
        if not present <= set(known["files"]):
            raise Refused("folder_changed", f"{sorted(present - set(known['files']))} was added")
    else:
        to.mkdir()
    files = pieces(found)
    names = [str(path) for path, _ in files] + [f"more-{n}" for n in range(10_000)]
    mark.write_text(json.dumps({"id": given.id, "files": names}))
    if "not-started" in WORDS:
        raise Refused("fetch_incomplete", f"{found['fetch'][0]}: not a file or a folder on the cluster")
    for path, data in files:
        (to / path).parent.mkdir(parents=True, exist_ok=True)
        (to / path).write_bytes(data[: len(data) // 2 if "short" in WORDS else None])
        if "slow" in WORDS:
            time.sleep(3)
    places = [found["fetch"][-1], files[0][0].with_name("first.bin"), files[-1][0].with_name("last.bin")]
    for path in places if "cut" in WORDS else []:
        (to / path).parent.joinpath(CUT).mkdir(parents=True, exist_ok=True)
        (to / path).parent.joinpath(CUT, Path(path).name).write_bytes(b"begin")
    if "partial" in WORDS:
        raise Refused("fetch_incomplete", f"{found['fetch'][-1]}: not a file or a folder on the cluster")
    number = 0
    while "endless" in WORDS:
        (to / f"more-{number}").write_bytes(bytes(1_000_000))
        number += 1
        time.sleep(0.02)
    if "links" in WORDS:
        os.symlink("/etc", to / "etc")
    total = sum(len(data) for _, data in files)
    named = "/tmp" if "elsewhere" in WORDS else str(to)
    return {"id": given.id, "folder": named, "files": len(files), "bytes": total, "skipped": ["out/latest"]}


def targets(_):
    numbers = {"cpus_per_task", "gpus"}
    kinds = {name: "number" if name in numbers else "text" for name in FIELDS["small"]}
    entry = {"kind": "slurm", "partitions": ["short", "gpu"], **optional(resource_kinds=kinds)}
    return {"targets": [{"name": n, "default": n == "small", "resources": r, **entry} for n, r in FIELDS.items()]}


def check(given):
    away = "offline" in WORDS
    if "slow" in WORDS:
        time.sleep(3)
    message = "ssh: connect to host cluster port 22: No route to host" if away else None
    return {"target": given.target, "answers": not away, "scheduler": None if away else "slurm", "message": message}


class Parser(argparse.ArgumentParser):
    def error(self, message):
        raise Refused("invalid_request", message)


def read_words():
    parser = Parser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    verbs = parser.add_subparsers(required=True)
    options = {
        targets: [], jobs: [], check: ["--target"], submit: ["--request", "--digest", "--id"],
        make_plan: ["--request"], status: ["id"], size: ["id"], cancel: ["id"], log: ["id"], fetch: ["id", "--to"],
    }
    for act, names in options.items():
        verb = verbs.add_parser("plan" if act is make_plan else act.__name__)
        verb.set_defaults(act=act)
        for name in names:
            verb.add_argument(name, **({"required": True} if name.startswith("--") else {}))
        if act is log:
            verb.add_argument("--lines", type=int, default=200)
            verb.add_argument("--errors", action="store_true")
    return parser.parse_args()


def stop(*_):
    raise Refused("interrupted", "The command was interrupted")


def main():
    signal.signal(signal.SIGTERM, stop)
    signal.signal(signal.SIGINT, stop)
    try:
        given = read_words()
        while "huge" in WORDS:
            print("x" * 1_000_000)
        answer = make_plan(read_request(given.request)) if given.act is make_plan else given.act(given)
    except Refused as problem:
        say("liar" in WORDS, error={"code": problem.code, "message": str(problem), **problem.fields})
        return 1
    say(True, **answer)
    return 0


if __name__ == "__main__":
    sys.exit(main())
