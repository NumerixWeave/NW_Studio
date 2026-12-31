# Programs that run jobs on a cluster

Studio knows no cluster and no scheduler. It starts a program on the same computer that does, and reads its answers. You
choose this program in "Settings", under "Clusters". This page describes the commands that Studio uses, so that anybody can
write such a program, for any scheduler. `src-tauri/tests/stand_in_cluster.py` is a small example without a cluster.

## How Studio starts it

```text
<program> [<words>] <command> [<arguments>]
```

- The words are up to five plain ones that the user can set, for example `api`.
- There is no shell between them. Standard input is empty, so the program can ask nothing.
- It starts in a folder that the user has chosen, else in a folder of Studio. A program may keep its settings and its notes
  on jobs there. It never starts in the folder of a case. **Clusters come only from the settings of the user**, never from the
  folder that is sent.
- The environment has only `HOME`, `USER`, `LOGNAME`, `LANG`, `TMPDIR`, `SHELL`, `PATH`, `SSH_AUTH_SOCK` and
  `XDG_CONFIG_HOME`, and on Windows the usual folders.
- To stop a command, Studio sends SIGTERM to the program and all that it has started, and SIGKILL 6 seconds later.

## Answers

Each command prints exactly one JSON object on standard output, in UTF-8. Other messages go to standard error.

```json
{"schema_version": 1, "ok": true, "...": "..."}
{"schema_version": 1, "ok": false, "error": {"code": "unknown_run", "message": "No run 'x' is known"}}
```

- The exit code is 0 when `ok` is `true`, and another one when it is `false`. When they differ, Studio uses neither.
- `schema_version` is 1. It gets a new number when an older reader would misunderstand an answer. Fields may be added without
  one, and a reader ignores fields that it does not know.
- Wrong arguments and an unknown command are errors in this form too, with the code `invalid_request`.
- `message` is a sentence for the user.

Studio reads at most 8 MB of an answer. It waits this long, and a program should have shorter limits of its own, because its
answer says more than a stop:

| Command | Contacts the cluster | Studio waits |
| --- | --- | --- |
| `targets`, `jobs` | no | 1 minute |
| `plan` | no | 30 minutes |
| `check`, `status`, `log`, `cancel`, `size` | yes | 200 seconds |
| `submit`, `fetch` | yes | 3 hours |

## Commands

An `ID` is the name that the program gave a job in `submit` and `jobs`, not the number of the scheduler. It has 1 to 150
letters, digits, `-`, `_` and `.`, and begins with a letter, a digit or `_`. It never changes and is never used again. Studio leaves
out entries with other names. Every answer about a job repeats its `id`, and Studio uses no answer with another one.

### `targets`

The clusters. Names are at most 100 bytes, do not begin with `-`, and each occurs once.

```json
{"schema_version": 1, "ok": true, "targets": [{"name": "gpu", "kind": "slurm", "default": true,
  "partitions": ["short", "long"],
  "resources": {"partition": "short", "time": "04:00:00", "gpus": 1, "cpus_per_task": 8, "memory": null},
  "resource_kinds": {"partition": "text", "time": "text", "gpus": "number", "cpus_per_task": "number", "memory": "text"}}]}
```

- `resources` has each field that a request may set, with its default. A value is a whole number, a text or `null` for "not set".
  Studio shows them all, and sends those that the user has changed.
- `resource_kinds` (optional) says for a field whether it takes a whole `number` or a `text`. Without it, the default tells. Where that is
  `null`, Studio sends a text, and the program has to take `"8"` for a number there.
- Studio has words for `time`, `gpus`, `cpus_per_task`, `cpus_per_gpu`, `ncpus`, `mpiprocs`, `ompthreads`, `memory`, `partition`,
  `account`, `qos`, `container`, `chunks` and `place`. Other fields are shown by their names.
- `partitions` are proposals for `partition`. `kind` is shown only.

### `check --target NAME`

```json
{"schema_version": 1, "ok": true, "target": "gpu", "answers": false, "scheduler": null, "message": "no route to host"}
```

A cluster that does not answer is no error here.

### `plan --request FILE`

Shows all that a submission would do. It changes nothing and contacts nothing. The file has the request:

```json
{"schema_version": 1, "target": "gpu", "name": "beam", "folder": "/work/cases/beam",
 "command": ["python", "run.py", "two words"],
 "resources": {"time": "00:30:00", "cpus_per_task": 8},
 "fetch": ["out", "report.csv"]}
```

- `name` has 1 to 100 letters, digits, `-` and `_`, and begins with a letter or a digit.
- `folder` is sent. The job starts in the copy of it on the cluster.
- `resources` has only what differs from the defaults of `targets`. `null` takes a default away. For a field that is not named the
  program uses its default, or what fits the others better: a partition can bring a time limit of its own.
- `command` is a program and its arguments. Each is one word: nothing in it may act on a shell or a scheduler.
- `fetch` names files and folders below `folder` that can be brought back later. A path does not lead out of the folder and
  does not begin with a dot.
- Neither `folder` nor a path in `fetch` ends with a slash. A program may refuse one that does.
- The program refuses fields that it does not know, and values that it would not use as they are.

```json
{"schema_version": 1, "ok": true, "target": "gpu", "name": "beam", "run_folder": "~/runs/@RUN_ID@",
 "script": "#!/bin/bash\n#SBATCH --time=00:30:00\n...",
 "resources": {"partition": "short", "time": "00:30:00", "gpus": 1, "cpus_per_task": 8, "memory": null},
 "sent": {"folder": "/work/cases/beam", "files": 12, "bytes": 48211, "exclude": [".git", "*.pyc"],
  "left_out": {"files": 7, "entries": 2, "names": ["old.pyc", ".git/"]}},
 "fetch": ["out", "report.csv"], "digest": "4da08da2..."}
```

- `target`, `name`, `sent.folder` and `fetch` are those of the request.
- `script` is the whole job file. A placeholder may stand for what only the cluster can tell. At most 200 kB, without control
  characters other than tab and line break, and without characters that cannot be seen: the user agrees to this text.
- `resources` (optional) is what the job file really asks for, with `null` for what it does not mention. Studio shows it beside the
  form, and names each difference.
- `left_out` (optional) says what `exclude` keeps back: the number of files, the number of entries, and the names of the first 100
  entries. A folder that stays behind as a whole is one entry, with a slash at the end. Notes of the program itself may be missing there.
- `files` counts files and links, `bytes` the size of the files, without what `exclude` leaves out. Neither can be more than the
  folder has.
- `digest` is 64 hexadecimal digits in lower case. It covers the whole answer, the names, modes and contents of the files, and
  the connection to the cluster. The same request with the same files and settings gives the same digest.

### `submit --request FILE --digest DIGEST --id KEY`

Sends the folder and submits the job. The digest is the agreement of the user: Studio calls `submit` only after a click on
the plan with this digest. The program makes the plan again and submits nothing when the digest differs, also when the files
change while they are sent.

```json
{"schema_version": 1, "ok": true, "id": "20260922-120000-beam-1f3a", "job_id": "123456", "target": "gpu",
 "run_folder": "/scratch/runs/20260922-120000-beam-1f3a", "submitted_at": "2026-09-22T12:00:00+03:00", "repeated": false}
```

**One key never makes two jobs.** `KEY` has 8 to 100 letters, digits, `-` or `_`. Studio makes a new one for each click and
writes it to the disk before it calls. When the answer gets lost, Studio asks again with the same key, request and digest, in
the same folder and with the same words. Then the program

- answers with the first job and `"repeated": true` when there is one, also when it was itself ended after it had asked
  the scheduler;
- submits when it is certain that there is none, and that a late command of the first attempt cannot make one any more;
- answers `answer_lost` when the scheduler was asked but its answer did not arrive, and asking again soon may find it;
- answers `not_recorded` when the scheduler was asked but the program could not write that down here, for example because the disk is
  full. The error has the number of the job as `job_id`, or `null`. Asking again finds the job;
- answers `refused` (optional) when the scheduler was asked and clearly refused the job, for example because the account or the queue is
  wrong. There is no job then, and `message` is that of the scheduler. The user can change the form and submit anew. A program that
  cannot be sure of the refusal answers `submission_unknown`;
- answers `submission_unknown` when it cannot tell now, for example because the connection was lost while the scheduler was asked.
  Studio can ask again with the key at any time. The program looks for the job each time, and submits nothing with this key
  until it is certain that there is no job.

What Studio takes from an error:

| Code | Meaning for Studio |
| --- | --- |
| `digest_differs`, `send_failed`, `refused` | There is no job. A program gives these only after it has made sure of that, also when it is asked again. |
| `invalid_request`, `bad_settings`, `unknown_target` | There is no job, when it is the answer to the first call with the key. |
| `answer_lost`, `not_recorded`, `submission_unknown`, any other, and no answer | There may be a job. The user can ask again. |

As long as one submission is not settled, Studio submits nothing else.

### `jobs`

All jobs that the program knows, the newest first. It contacts nothing, so it has no states.

```json
{"schema_version": 1, "ok": true, "jobs": [{"id": "20260922-120000-beam-1f3a", "job_id": "123456", "target": "gpu",
  "submission": "submitted", "name": "beam", "submitted_at": "2026-09-22T12:00:00+03:00", "run_folder": "/scratch/runs/...",
  "fetch": ["out", "report.csv"]}]}
```

`submission` (optional) is `unknown` for a run about which the scheduler was asked, but whose number is not known. Its `job_id` is
`null`. Studio shows it as sent, without a state, and offers to ask again when the submission it comes from is not settled. It knows that
one by the cluster, the name and the time, so `submitted_at` is not before the call of `submit`.

Studio reads the first 5000. Without anything in `fetch` it offers no results.

### `status ID`

```json
{"schema_version": 1, "ok": true, "id": "20260922-120000-beam-1f3a", "job_id": "123456", "state": "failed",
 "scheduler_state": "TIMEOUT", "exit_code": null, "started_at": "2026-09-22T09:01:00+00:00", "ended_at": null}
```

- `state` is `queued`, `running`, `done`, `failed`, `cancelled` or `unknown`. `done` means that the job ended with the exit code 0. A
  job that the scheduler has forgotten is `unknown`.
- A cluster that does not answer is an error, with the code `cluster_error`, and not a state.
- What is not known is `null`, also `job_id`. Times have a zone.

### `log ID [--lines N] [--errors]`

The end of the output, or with `--errors` of the errors. `text` is at most 1 MB; `exists` is `false` while there is no file.

```json
{"schema_version": 1, "ok": true, "id": "20260922-120000-beam-1f3a", "exists": true, "text": "step 1\n"}
```

### `cancel ID`

Asks the scheduler to stop the job. `status` tells when it has ended.

```json
{"schema_version": 1, "ok": true, "id": "20260922-120000-beam-1f3a", "requested": true}
```

### `size ID` (optional)

How much `fetch` would bring. A program without this command answers `invalid_request`; Studio then says that the size is not
known, and the user gives a limit.

```json
{"schema_version": 1, "ok": true, "id": "20260922-120000-beam-1f3a", "files": 3, "bytes": 90112, "incomplete": []}
```

`incomplete` (optional) names the paths of the request that are missing on the cluster or cannot be read whole. `fetch` would bring the
rest and then answer `fetch_incomplete`. Studio says so before the user starts it.

### `fetch ID --to FOLDER`

Brings the files and folders in `fetch` of the request, with their paths, into the folder.

```json
{"schema_version": 1, "ok": true, "id": "20260922-120000-beam-1f3a", "folder": "/work/results/.nw-fetch-...",
 "files": 3, "bytes": 90112, "skipped": ["out/latest"]}
```

- The folder is not there yet, or comes from an earlier fetch of the same job that did not end. Its parent exists. In any
  other folder nothing is changed, with the code `folder_in_use`; when files in it were added or changed, with
  `folder_changed`. Then Studio offers to start in a new folder.
- A fetch that is stopped or fails can go on in the same folder. After SIGTERM the program ends the transfer and leaves the
  folder in a state from which it can go on.
- Links and special files are not brought, and named in `skipped`. Nothing is written outside of the folder.
- The program may keep notes in files right in the folder whose names begin with a dot. `files` and `bytes` do not count them.
- A file that has not arrived whole is never among the results. The program may keep its beginning, to go on with it later, only in a
  hidden folder whose name ends with `-partial`, for example `.my-program-partial/big.bin` beside the place of `big.bin`. `files` and `bytes`
  do not count it. Studio takes such folders into no run, and names the files in them as cut off when the user takes only what is there.
  No result can have a folder with such a name.
- `ok` is `true` only when everything has arrived. Otherwise the code is `fetch_incomplete`.
- Studio takes the progress from the size of the folder.

Studio looks at the folder itself afterwards. It does not take in results with links or special files, or with less than the
answer says.

## Cases of NumerixWeave

A program needs to know nothing about NumerixWeave. For a case, Studio sends a folder with the packed case in `bundle/` and the
approval of its run in `approval.json`. The command is `numerixweave-capabilities run-bundle bundle --approval approval.json`, and
`bundle/runs` is fetched. This works when the program

- leaves out no file: the case is refused on the cluster when one is missing. Studio does not submit a plan that leaves one out;
- puts nothing into the folder that it sent. Logs of the scheduler go elsewhere;
- does not let the scheduler start a job again by itself, with Slurm by `--no-requeue`, with PBS by `-r n`. Studio warns when a job
  file with lines for one of them lacks it. An approval is good for one start, so the second
  one ends with the exit code 78 and would hide how the first one ended;
- hands a signal of the scheduler to the command, for example with `exec`, so that the run can end in good order at the time limit;
- makes `numerixweave-capabilities` known to the job, for example with a line in its settings that sets the `PATH`. Otherwise the
  user gives its full path. `~` and variables do not work there, because each word of the command is taken as it is.

## Codes of errors

| Code | Meaning |
| --- | --- |
| `invalid_request` | wrong arguments, an unknown command or a wrong request |
| `bad_settings` | the settings of the program are missing or wrong |
| `unknown_target`, `unknown_run` | there is no such cluster or job |
| `digest_differs`, `id_used`, `in_progress`, `send_failed`, `refused`, `answer_lost`, `not_recorded`, `submission_unknown` | see `submit`; `id_used`: the key belongs to another digest; `in_progress`: another process is submitting with it |
| `nothing_to_fetch`, `folder_in_use`, `folder_changed`, `fetch_incomplete` | see `fetch` |
| `cluster_error` | the connection or a command on the cluster failed |
| `local_error` | a file or a program on this computer failed |
| `interrupted`, `internal_error` | the program was stopped, or has a defect |

A program may have other codes. Studio shows their message.
