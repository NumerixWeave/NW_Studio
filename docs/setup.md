# Source setup and first run

NumerixWeave Studio is an independent local client. NumerixWeave owns the
capability service and the TiFEM, TiFFT, and TiPF providers.

## Install NumerixWeave from PyPI

Studio needs a Python 3.12 environment with the capability service and the
providers. The simplest is a standalone environment from PyPI (macOS arm64,
Linux x86_64 or aarch64):

```bash
python3.12 -m venv ~/nw-env
~/nw-env/bin/pip install "numerixweave-engine[all]" "nw-capabilities[server]"
~/nw-env/bin/python -m nw_capabilities probe --json   # "classification": "ready"
export NUMERIXWEAVE_VENV=~/nw-env
```

Then build and launch Studio from the same shell:

```bash
git clone https://github.com/NumerixWeave/NW_Studio.git
cd NW_Studio
pnpm install
pnpm tauri dev
```

To work on NumerixWeave itself, use a checkout instead (below).

## Install from a NumerixWeave checkout

```bash
git clone https://github.com/NumerixWeave/NumerixWeave.git
cd NumerixWeave
# --extra server installs the server extra of nw-capabilities (FastAPI, uvicorn);
# the workspace requires Python 3.12, which uv selects or downloads.
uv sync --all-packages --extra server
uv run python -m nw_capabilities probe --json

cd ..
git clone https://github.com/NumerixWeave/NW_Studio.git
cd NW_Studio
pnpm install
export NUMERIXWEAVE_OPENAPI="$(cd ../NumerixWeave && pwd)/libs/nw-capabilities/src/nw_capabilities/openapi-v1.json"
pnpm gate:provider-onboarding
pnpm ci:research
cargo test --manifest-path src-tauri/Cargo.toml
pnpm tauri dev
```

`NUMERIXWEAVE_OPENAPI` is the explicit cross-repository protocol authority.
`pnpm ci:research` fails closed when it is absent and checks both the generated
client and byte-for-byte protocol synchronization before tests and the build.

In the workspace picker, choose the NumerixWeave checkout folder. Studio
looks for a `pyproject.toml` containing `[tool.uv.workspace]` in that folder
or up to eight directories above it. It saves the workspace and uses
`.venv/bin/python` under the manifest’s directory.

For a standalone environment on macOS or Linux, set `NUMERIXWEAVE_VENV` to
the environment directory before launching Studio from the same shell. Studio
checks `$NUMERIXWEAVE_VENV/bin/python` first, so this route works without a
workspace manifest or saved configuration. Both pickers and the environment
variable use the Unix interpreter layout. The standard Windows
`Scripts/python.exe` layout is unsupported.

The Rust shell verifies that Python and launches `python -m nw_capabilities serve` with an
ephemeral loopback port and token. Until the service reports ready, the window
shows the workspace setup prompts instead of the editor.

Compatibility is intentionally simple: Studio and the service must have the
same protocol major. A mismatch stops before document mutation and names the
expected and observed versions. Unknown additive fields in the same major may
be ignored.

## Create or open a configuration

1. Select TiFEM, TiFFT, or TiPF.
2. Press **New from example** to start from an example of the application, or
   **Open YAML** to load a file.
3. Use provider-guided pages or the complete schema editor. Known widgets are
   conveniences; provider evaluation remains authoritative.
4. Resolve diagnostics and inspect the canonical YAML.
5. Save to a chosen path, then start or cancel the run from the Run inspector.

Saved documents use the selected path. Run records show stdout, stderr, status,
and provider-reported artifacts. Outputs stay under the selected run/output
directory.

Results of each run go to a folder of its own below the results folder. Press
**Settings** to choose that folder and the size from which Studio warns.

## Results of older versions and of a cluster

**Runs** can show the results of a run that has a list of them, the file `view.json`. For a run without one, for example of an
older NumerixWeave, Studio looks at its files. When it knows them, it says what you will see and what is missing or not
certain. **Make these results readable** then adds the list. Nothing is written before that click, and no file of the run is
changed.

For runs that lie elsewhere, for example fetched from a cluster, press **Add runs from a folder…**. Choose the folder of one
run, or the folder that has the folders of several. They are listed where they are and not copied. Studio writes nothing
there and keeps its list of the results in its own data folder. When another run is put at the same place, Studio does not
use that list for it and offers to make a new one. The folders that you have added are shown above the runs, also when one is not
available now. **Take off the list** leaves its files as they are, and removes what Studio keeps about their results. The regions and node sets of a mesh are shown when its Abaqus input file is in the
folder of the run, beside `config.yaml` or at the place that this file names. Fetch `config.yaml` too: without it, Studio
cannot tell which stress and which strain a run holds.

When the files of a run say more later than the list that Studio made, for example after you fetched more steps, **Runs**
says so above the results. **Update the list** makes it again, and results that are open are shown again from the start.

When the Abaqus input file of a mesh lies elsewhere, press **Choose the mesh file…** in the same place. Studio reads the file and says what
it found. It uses the file only when it has the same nodes and elements as the run, with the `scale_factor` of `config.yaml`.
Then make or update the list: the regions and node sets are kept in it, and the file is not needed any more.

## Jobs on a cluster

Studio needs a cluster program: one that knows your clusters and has the commands of [`cluster-runner.md`](cluster-runner.md), such as
[`nw-runner`](https://github.com/NumerixWeave/nw-runner) for Slurm and PBS, which needs no words before its commands. In
**Settings**, under **Clusters**, press **Choose the cluster program…**. Set the words before each command and the folder to start in when the
program needs them; **Start in a folder of Studio** takes that folder back. Studio then lists its clusters, and **Check the connection** asks one of them. A sign-in has to work without a
question, for example with an SSH key, because Studio cannot answer one.

To submit a job, press **Send a job to a cluster…** in **Runs**, or choose a cluster under **Where to run** where you start a run.

1. Choose the cluster and what is sent:
   - **The open case, as it is saved.** This needs a NumerixWeave that can pack a case, on this computer and on the
     cluster. The public beta 2026.12.2 cannot; later versions can. Studio says when yours cannot. It freezes the case in
     the folder `frozen` beside it, and packs it with all its input files. Choose what it runs on. The cluster needs the same version of the
     application. When the job does not find NumerixWeave there by its name, give its full path, beginning with `/`. Studio remembers it
     for this cluster.
   - **A folder that you have prepared**, in which all paths are right on the cluster. Say what runs there, one word on each line, and which
     files and folders you want to fetch later. Studio does not check them.
2. Set the resources, such as time, processors and GPUs.
3. **Show the plan** names the files and their size, what stays behind, the resources, and the whole job file. When the cluster
   program sets a resource otherwise than the form, the plan says so. Nothing is sent before the next click.
4. **Submit this job** sends exactly this plan. After any change you have to plan again. For a case, this
   click also writes the approval of the run, a small file that is sent too. Without it NumerixWeave starts nothing on the cluster, and it
   is good for one start.

When the connection breaks off, **Runs** lists the submission as not settled. **Ask again** finds the job, or submits it when there is
none. It never makes a second one. A job about which the scheduler was asked, but whose number is not known, is
listed as **Sent, number not known**, and has **Ask again** too. Until it is settled, Studio submits nothing else. **Set aside** forgets such a submission: its job may be
running all the same, and submitting again can then make a second one. A submission that made no job is listed with the reason until you
dismiss it.

Jobs belong to the cluster program, its words and the folder that it starts in. When you change one of these, **Runs** no longer
lists earlier jobs, but names them and says what to set to follow them again.

**Runs** shows the state of each job with the time of the last answer. While the page is open, Studio asks once a minute about the
jobs that you submitted from it and that have not ended, and less often when a cluster does not answer. **Fetch results…** first
says how much there is, and which of the named results are missing. The results arrive in a hidden folder `.nw-fetch-…` in the results folder, which becomes a run of its own when all is
there. A fetch that was stopped can go on. When some of the named results are missing, for example because the job failed,
**Take what is there** makes a run of the others. It is marked as incomplete and names what is missing, the end of the job and its log. For a job
that is not known to have ended, Studio asks first. No earlier run is replaced.
A fetched run is shown like one of this computer. When it has no list of its results, see "Results of older versions and of a cluster" above.

## Work with an agent from your terminal

An agent that you start in a terminal can work on the case that is open in Studio, on macOS and Linux. You see each change
before it is made, and allow or refuse it in Studio.

1. Open the case in Studio, press **Agent**, and press **Connect** beside **Agent from a terminal**.
2. Add Studio to your program. You do this once. The panel shows the line with the right path in place of `<Studio>`, ready to
   copy:

   | Program | Line for the terminal |
   |---|---|
   | Claude Code | `claude mcp add --scope user nw-studio -- <Studio> --agent-relay` |
   | Codex (experimental) | `codex mcp add nw-studio -- <Studio> --agent-relay` |
   | Copilot CLI (experimental) | `copilot mcp add nw-studio -- <Studio> --agent-relay` |
   | Grok (experimental, not tried) | `grok mcp add nw-studio -- <Studio> --agent-relay` |
   | Antigravity (experimental) | `agy mcp add nw-studio -- <Studio> --agent-relay` |

3. Start the program in the terminal. Start it again if it was open already.
4. Tell it: `Work with me in NumerixWeave Studio`. The panel then shows that it is connected, and what the program calls itself.

Now you can write in the panel, or go on in the terminal. For what you ask in the terminal, the panel shows **Asked in the
terminal**. Save the case first: Studio lets nothing begin over changes that are not saved.

- The program and Studio can be started in any order. One program at a time works on the case.
- The fields of the case are locked while the agent works. They are free again when it has answered, when you press **Stop**, when
  the connection is lost, or when nothing came from it for five minutes.
- After **Stop**, Studio also refuses what you ask in the terminal, until you send a message in the panel or press **Allow requests
  from the terminal**.
- When the program does not read your message, tell it the sentence of step 4 again.
- When you move Studio to another folder, add it to your program again.

The program has its own tools for files and commands, so it can also change the case without asking in Studio. Studio then stops
and says so, but cannot prevent it. See [`known-limitations.md`](known-limitations.md).

## Local models

Studio offers the models that are loaded in LM Studio and can use tools. For another server that works like the one of OpenAI,
open **Settings**, **Local models**, and give its address, for example `http://127.0.0.1:8080`. This is experimental and was not
tested. The server has to support tools. Studio says whether the case stays on this computer or to which other one it goes. It
stores and sends no key, and cannot use addresses with `https` yet.

## Pictures and films with Blender

For a run on a mesh that Studio can show, **Runs**, **Show the results** has a part **Render with Blender**. It needs two
things:

- [Blender](https://www.blender.org/download/). Studio looks where Blender is usually installed. Otherwise press
  **Choose Blender…**.
- [NW Blender](https://github.com/NumerixWeave/NW_blender), a free project. Download it, unpack it, press
  **Choose NW Blender…** and pick the folder that has the file `render_preset.py`. Studio keeps your choice.

Turn the part as you want it, then choose what to draw: this step, all steps as pictures, or all steps as a film (MP4). The
picture shows the same faces, numbers and colours as the window. Its text names the field, whether the values are raw or
recovered, the range, the step and its time, the unit, and that eroded elements are left out. All steps have one range of colours.
**Custom** also offers other colours, a white background and a brighter picture. With a newer NW Blender, **Light** and
**Element lines** show the shape of the part, and **Scale** can go below it. **Cutaway of two limits** shows where two numbers
are beyond a limit, also inside of the part: choose the numbers and type the limits. Set a cut first to look into it.

Press **Render** and choose the file or folder. Studio never replaces a file without asking. **Stop**, closing the
results or closing Studio ends Blender; pictures that are finished stay.

## Troubleshooting

- **No NumerixWeave on this computer:** Studio lists the runs in the results
  folder and in the folders that you have added, and shows their results. "Settings" changes the results folder.
- **Python unavailable:** save the workspace with the workspace picker first.
  Then use the Python picker to choose the folder containing `.venv/bin/python`.
  That folder must also be within eight levels of the uv workspace manifest.
- **Provider missing:** in NumerixWeave run `uv sync --all-packages --extra
  server`, then confirm `probe --json` lists all three apps.
- **Provider import failure:** the failed provider is isolated in discovery;
  reinstall that member and use its diagnostic without changing other apps.
- **Protocol mismatch:** update one checkout so both use the same protocol
  major. There is no legacy compatibility mode.
- **Run failure:** inspect the run's stdout/stderr and reproduce the saved YAML
  using the provider's source command when deeper debugging is needed.

macOS is the primary development platform; Linux arm64 is also tested and
Windows is not tested. See
[`known-limitations.md`](known-limitations.md) for the deliberately narrow
research-code support boundary.
