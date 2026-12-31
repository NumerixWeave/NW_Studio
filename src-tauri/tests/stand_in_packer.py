#!/usr/bin/env python3
"""Stand-in for the case tools of NumerixWeave: ``freeze``, ``bundle`` and ``bundle-check``.

It writes the files that the real ones write, as far as Studio reads them, and loads no application. The
words in the file ``packer`` beside the case say what goes wrong. A
file ``old`` beside this program makes it a version that cannot pack a case.

  not-ready  the case cannot be frozen
  refuses    packing is refused with a sentence
  problem    the check of the bundle finds a problem
  forged     the digest in bundle.json belongs to something else
  other      the answers name another digest than the file
"""

import hashlib
import json
import os
import shutil
import sys
from pathlib import Path

HERE = Path.cwd()
try:
    WORDS = set((HERE / "packer").read_text().split())
except OSError:
    WORDS = set()


def sha256(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def option(name):
    return sys.argv[sys.argv.index(name) + 1]


def digest_of(members):
    text = json.dumps(members, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
    return "sha256:" + hashlib.sha256(text.encode()).hexdigest()


def refuse(text):
    print(text, file=sys.stderr)
    sys.exit(2)


def confirm_listed(path):
    listed = Path(os.environ["XDG_CONFIG_HOME"], "numerixweave", "case-folders.txt").read_text().splitlines()
    if not any(Path(path).resolve().is_relative_to(Path(folder).resolve()) for folder in listed):
        refuse(f"{path} is not in a listed folder")


def freeze(path):
    case = Path(path)
    confirm_listed(case)
    # As the real one: the checksum is the second word, and no option.
    if len(sys.argv) != 4 or sys.argv[3] != sha256(case):
        refuse("The case has changed")
    if "not-ready" in WORDS:
        findings = [{"level": "warn", "message": "small"}, {"level": "block", "message": "The mesh is missing."}]
        print(json.dumps({"frozen": False, "findings": findings}))
        return 1
    folder = case.parent / "frozen" / f"{case.stem}-{sha256(case)[:12]}"
    folder.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(case, folder / "case.yaml")
    lock = folder / "experiment.lock.json"
    lock.write_text(json.dumps({"app_id": "app", "frozen_from": str(case)}))
    print(json.dumps({"frozen": True, "lock_file": str(lock)}))
    return 0


def bundle(lock):
    confirm_listed(lock)
    if "refuses" in WORDS:
        refuse("Nothing was bundled: the mesh includes a file by an absolute path.")
    out, frozen = Path(option("--out")), Path(lock).parent
    (out / "inputs/1").mkdir(parents=True)
    shutil.copyfile(frozen / "case.yaml", out / "case.yaml")
    shutil.copyfile(lock, out / "experiment.lock.json")
    (out / "inputs/1/mesh.inp").write_text("*NODE\n")
    names = ["case.yaml", "experiment.lock.json", "inputs/1/mesh.inp"]
    files = [{"path": n, "size": (out / n).stat().st_size, "sha256": sha256(out / n)} for n in names]
    members = {"format": "numerixweave-case-bundle", "version": 1, "title": "Bär", "files": files}
    digest = digest_of({**members, "title": "x"} if "forged" in WORDS else members)
    (out / "bundle.json").write_text(json.dumps({**members, "digest": digest}, indent=2, ensure_ascii=False))
    print(json.dumps({"bundle": str(out), "digest": "sha256:" + "0" * 64 if "other" in WORDS else digest}))
    return 0


def bundle_check(folder):
    digest = json.loads(Path(folder, "bundle.json").read_text())["digest"]
    problems = ["case.yaml has changed."] if "problem" in WORDS else []
    print(json.dumps({
        "ok": not problems, "digest": digest, "title": "Bär", "application": "app", "package_version": "1.2",
        "differences": ["nw-extra is version 2 here."], "warnings": ["The mesh is coarse."], "problems": problems,
    }))
    return 1 if problems else 0


def main():
    verbs = {"freeze": freeze, "bundle": bundle, "bundle-check": bundle_check}
    if Path(sys.argv[0]).with_name("old").exists():
        del verbs["bundle"], verbs["bundle-check"]
    if len(sys.argv) < 3 or sys.argv[1] not in verbs:
        refuse("invalid choice")
    if sys.argv[2] == "--help":
        print("usage: numerixweave-capabilities bundle [-h] --out FOLDER lock")
        return 0
    return verbs[sys.argv[1]](sys.argv[2])


if __name__ == "__main__":
    sys.exit(main())
