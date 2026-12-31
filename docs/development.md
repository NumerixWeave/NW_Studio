# Development

NumerixWeave Studio is an independent desktop client. Runtime integration with
NumerixWeave is **only** through an installed capability service process.
Studio must not import, `PYTHONPATH`, or otherwise read NumerixWeave
application source.

## Prerequisites

- Rust >= 1.88 (2021 edition)
- Node.js >= 22.13 (required by pnpm 11)
- pnpm 11.0.9, pinned by `packageManager` in `package.json`
  (`corepack enable` selects it automatically)
- A NumerixWeave **workspace Python** that already has `nw-capabilities[server]`
  and at least one capability provider installed (`uv sync --all-packages --extra server`
  in that workspace; `--extra server` selects the `server` extra of `nw-capabilities`)

`uv` is used by the selected NumerixWeave environment. It is not required to
typecheck or unit-test this repository.

## Client commands

From this repository root:

```bash
pnpm install
pnpm generate:api
pnpm gate:provider-onboarding
pnpm ci:studio
export NUMERIXWEAVE_OPENAPI="$(cd ../NumerixWeave && pwd)/libs/nw-capabilities/src/nw_capabilities/openapi-v1.json"
pnpm ci:research
cargo test --manifest-path src-tauri/Cargo.toml
cargo build --manifest-path src-tauri/Cargo.toml
```

`pnpm generate:api` writes `src/platform/api.generated.ts` from the pinned
`protocol/openapi-v1.json`. Do not hand-edit the generated file. CI regenerates
it and fails on a diff. `pnpm ci:studio` is checkout-independent and protects
the ordinary frontend job. `pnpm ci:research` additionally byte-compares the
protocol with the explicit `NUMERIXWEAVE_OPENAPI` authority. Both commands fail
if generated types contain
`tifem` / `tifft` / `tipf` / `SimConfig`. `pnpm check:source-imports` rejects a
sibling `file:../NumerixWeave` dependency and NumerixWeave `apps/*/src` reads.

The separate `Public NumerixWeave protocol compatibility` CI job is dormant
while the repository variable `NUMERIXWEAVE_PUBLIC_RELEASE_REF` is unset. Set it
to an immutable `public-beta-*` release tag once a NumerixWeave release that
carries the capability service is published in the public
`NumerixWeave/NumerixWeave` repository; do not set it while that repository is
still private, even if the tag exists. The job then compares Studio's protocol
copy with that release without giving Studio credentials for the private
development repository.

`pnpm tauri dev` opens a packaged window and is optional. It needs a display.

### Opt-in packaged-workspace test

`cargo test` skips
`real_packaged_probe_reports_three_providers_and_idle_restart_is_clean`
(`src-tauri/tests/capability_service_spawn.rs`) unless
`NUMERIXWEAVE_PACKAGED_WORKSPACE` names a NumerixWeave checkout. With it set,
the test launches the real capability service from that workspace's
`.venv/bin/python` (the same `python -m nw_capabilities` probe and launch the
app uses), checks that the service reports the `tifem`, `tifft` and `tipf`
providers and answers an authenticated health check, shuts it down, then does
the same launch again to prove an idle restart is clean and the port is
released.

Prerequisites: the workspace has a synchronized `.venv`
(`uv sync --all-packages --extra server` in NumerixWeave, so
`nw-capabilities[server]` and all three providers are installed). The test
fails, rather than skips, when the variable is set but `.venv/bin/python` is
missing.

```bash
NUMERIXWEAVE_PACKAGED_WORKSPACE="$(cd ../NumerixWeave && pwd)" \
  cargo test --manifest-path src-tauri/Cargo.toml --test capability_service_spawn \
  real_packaged_probe
```

## Select a NumerixWeave workspace Python

1. Install NumerixWeave in its own clone (`uv sync --all-packages --extra server`;
   without the extra the capability service cannot start).
2. Launch Studio and choose the NumerixWeave checkout folder when prompted.
3. Studio probes and then spawns the **installed** module:

   ```bash
   python -m nw_capabilities serve --port 0
   ```

Do **not** add a sibling-source import of `libs/nw-capabilities`, `apps/tifem`,
or any other NumerixWeave tree. The service must come from the selected
environment's site-packages.

There is one launch path and one protocol authority. Studio does not carry a
legacy backend selector or TiFEM-specific compatibility routes.

## What this repository must not contain

- a Python FastAPI / `nw_capabilities` server implementation
- simulation-provider implementation
- a git submodule of NumerixWeave
- a copied `apps/*/capabilities` tree
- `file:../NumerixWeave` or other unpinned sibling checkout dependencies

The primary frontend CI job checks out **only** this repository. The
separate, dormant compatibility job reads only an immutable public
`NumerixWeave/NumerixWeave` release tag.

## Tests and fixtures

`tests/scenarios/` reads in-tree fixtures under `tests/fixtures/`. No test reads
a sibling NumerixWeave checkout. For the complete first-run guide and failure
messages, see [`setup.md`](setup.md).

## The gate for agents

`src-tauri/src/agent/` holds the way from an AI agent to a case. An agent
reaches the case tools of NumerixWeave only through the gate, which lets reads of the open case and
its input files pass, holds every change until the user clicks, and refuses everything that is not
in its closed table. `tests/agent_gate.rs` tests it against an agent and case tools that misbehave.
One test uses the real case tools and starts no simulation:

```bash
NW_CASE_TOOLS=/path/to/.venv/bin/numerixweave-capabilities NW_CASE=/path/to/case.yaml \
  cargo test --manifest-path src-tauri/Cargo.toml --test agent_gate -- --ignored
```

The panel is `src/workflows/agent_panel.ts`. It offers the models that
are loaded in LM Studio and can use tools; Studio looks for its server at `127.0.0.1:1234`, or
at the address in "Settings" (`src-tauri/src/agent/local.rs`). On macOS and Linux it also offers an
agent from a terminal, and the installed Codex and Antigravity when the user has signed in there
(`src-tauri/src/agent/codex.rs`, `agy.rs`). For trying it out, the feature `stand-in-agent` adds an agent without a model that follows
written orders (`src-tauri/src/agent/stand_in.rs`):

```bash
pnpm tauri dev --features stand-in-agent
```

### Agents from a terminal

A program in a terminal starts Studio's own program with `--agent-relay` as its MCP server. These files hold the way:

- `relay.rs` answers the program. It greets and lists the tools also when Studio is closed, because many programs read the list
  only once. For each call it looks for Studio anew when the connection is gone.
- `address.rs` is the socket at which Studio is found, in a folder with rights 0700. The first Studio holds a lock on it, so a
  socket that a crash has left is replaced.
- `offer.rs` is the list of tools, always the same. What the installed NumerixWeave says about them comes with the first answer.
- `terminal.rs` joins the calls to the conversation. The first call of a tool connects a program, not its greeting: every session of
  a program starts all its servers.

A turn begins with a message in the panel, or with a call while none is open. The window then locks the case before the turn
begins. A call that waits longer than its program allows ends with an answer that says so, and the same call again goes on with it;
the request goes to the gate once.

`tests/agent_terminal.rs` plays the program and the window. To try a real program, close Studio and give the orders of the window in a
file, or type them (the test lists them):

```bash
printf 'connected\nmessage Set the number of steps to 200\nyes\nanswer\n' > /tmp/orders.txt
NW_SCRIPT=/tmp/orders.txt NW_CASE_TOOLS=/path/to/.venv/bin/numerixweave-capabilities NW_CASE=/path/to/case.yaml \
  cargo test --manifest-path src-tauri/Cargo.toml --test agent_terminal -- --ignored --nocapture real_program
```

It works on a copy of the case, and prints the program to add and all that the window would hear. Without `NW_CASE_TOOLS` it uses case tools that only play their part.

### Kept conversations

A new conversation can go on from a place in a kept one. `src-tauri/src/agent/earlier.rs` makes the
record. An agent gets it before a message whenever its own memory is empty (`Turn::text_for`).

Conversations are kept in the application's data folder, one file each, until the user deletes
them. `src-tauri/src/agent/history.rs` says what is in them and what is not.

## Jobs on clusters

`src-tauri/src/cluster/` starts the cluster program of the user and reads its answers. `docs/cluster-runner.md` is the contract. A
change of it that an older program would misunderstand needs a new `schema_version`.

- `program.rs` starts one command in a group of its own, with a small environment and limits of time and size. An answer whose
  exit code says something else than `ok` is none.
- `answers.rs` checks each answer against what was asked. A path in an answer is only shown, never opened. Characters that cannot
  be seen are replaced, but a job file with them is refused, because the user could not agree to it.
- `store.rs` has the notes in the data folder of Studio, under `cluster/`. The note of a submission is on the disk before the
  program is asked, together with the program, its words and its folder: another program would not know the key. A note that cannot be read
  stops all submissions, because it may be a job.
- `work.rs` keeps the plan that was shown last. `submit` takes only its digest, once. `is_surely_no_job` says which errors settle a
  submission; anything else leaves it open.
- A fetch goes to a hidden folder in the results folder. `check_fetched` looks at it, then it is renamed to a run with a free name.
  Its `studio-run.json` says where it came from.
- `Take` says whether results become a run when others are missing. The program gives one error for missing results and for a transfer that
  broke off, so `size` is asked before, and no less may have arrived. Unfinished files, which `is_for_cut` in `folder.rs` knows by their
  folder, do not count. They are removed only when the run is made, because until then a fetch can go on with them.
- `bundle.rs` has all that Studio knows about packed cases: names of commands and files, the approval, and exit codes. The
  installed NumerixWeave is asked whether it has the command `bundle`; no version number is compared. It freezes, packs and checks. Studio
  computes the digest of the bundle itself too, because the approval names it.
- The approval lies beside the bundle in the folder that is sent, so it changes the digest of the plan, and it must not exist before the
  click. `approve` in `work.rs` therefore makes the plan again without it, which has to be the one that was shown, writes the
  approval, and plans once more. That plan may differ in this one file only. Its digest is what is submitted.
- Folders for plans, `plans/case-…` and `plans/plan-…`, go with the plan or with Studio. `clean_up` removes at the start what a killed
  Studio left there, unless a submission that is not settled needs it. When a note cannot be read, nothing is removed. It looks only in
  `plans/`: a cluster program without a chosen folder works in the folder above, and may keep things of its own there.
- `ended.json` has the clicks that made no job, because the dialog may be closed when that becomes known. `programs.json` has the path of
  NumerixWeave on each cluster.
- The window sends only the resources that the user has changed. A program can then fit its other defaults to them, and `resources` of
  the plan says what came out. `paintPlan` compares it with the form.
- A listed run with `submission` `unknown` is never looked at or cancelled, because the program has no number for it. `submissionOf` in
  `cluster_jobs.ts` finds the open submission that it comes from, by cluster, name and time.
- A look at a job says whether the cluster was silent. Only then do its other jobs wait for the next round.
- An attempt that broke off goes on with the same key, files and approval.
- Nothing in `agent/` uses this module, and its table of tools has no command for it. A test holds this.

In the window, `src/workflows/cluster_section.ts` is the part of the settings, `cluster_submit.ts` the dialog with the plan, `where_to_run.ts`
the choice in the Run step, and `cluster_jobs.ts` the list in Runs. Only that list asks clusters without a click, and only while it is in sight.

`src-tauri/tests/stand_in_packer.py` takes the place of the case tools in the tests.

To try the window by hand, choose `src-tauri/tests/stand_in_cluster.py` as the cluster program and an empty folder to start in. Put
words in the file `behaviour` in that folder to make it slow, offline, failing or lying. The text at the top of the
program lists them. With a run in the folder `results` there, a fetch brings a copy of it:

```bash
echo "offline" > <folder>/behaviour
```

## Results for the 3D view

`src-tauri/src/view/` reads the raw arrays of a run. A run that can be
shown has an index, `view.json`, in its output folder; the types in `view/index.rs` are its format. The
index names a mesh or a grid, the steps, and for each field its file, number type, shape and place.
Studio reads nothing else about a run to show it, so that needs no code for a single application. The one part that knows
the files of the solvers is `view/older/`, which makes an index for a run that has none.

- `index.rs` checks the index and reads arrays in pieces. A file must lie in the folder of the run and
  have the length that the index says.
- The programs of NumerixWeave write the index with each run. Its `regions` and `run` become the materials, the formulation and
  static or dynamic of `facts.rs`, where `mesh.materials`, `cells.formulation` and `analysis` are the words of Studio's own index.
  Where both are there and differ, neither counts, and the reason is shown where it is needed. The kind and the model of a region
  name a law only where nothing else can be meant. "elastic-plastic" stays a question, because the index does not say whether there is an
  equation of state or another yield surface, and "user law" too. The programs name no quantity for a displacement, a velocity, an
  acceleration and `peeq`. `name_quantities` does, only for an index that `tiprpo` made, because it always has these names.
  -1 in `element_region` is an element without a region: a group of its own, with no material until the user names one.
- The small runs in `view/tests/solver/` come from the writer of these programs. Make them again when the format changes.
- `surface.rs` finds the faces that belong to one element only, and the faces that a cut lays open. A cut hides
  whole elements, so that every number on it is one of the file. Eroded elements are hidden in the same way: a field
  with the quantity `eroded` names them for each step.
- `field.rs` makes one number for each node or element, or for each cell of one layer of a grid. Values
  at integration points become their mean, weighted by volume.
- `volumes.rs` computes these volumes where the index names no `point_volumes` and the rule is known: the weight of the
  point times the determinant of the Jacobian, before any displacement. Only the shares within an element are kept, 4
  bytes for each point, or nothing when all are equal. An element has a plain mean when a determinant is zero, is lost in the
  rounding of the coordinates, or changes its sign. A mirrored element has the same sign everywhere, so it is
  weighted like the others. Above 50 million points all means are plain: the first picture would take several times
  as long, and much more memory.
- `tensor.rs` has the invariants and principal values of a stress or a strain, and gives the window each number with its
  name, its unit and what one has to know about it. What a field is comes only from the keys `quantity` (`stress` or
  `strain`), `measure` (such as `Cauchy`, `small strain`, `Green-Lagrange`, `first Piola-Kirchhoff`) and, for a strain,
  `shear` (`tensor` or `engineering`), never from the name of the field. Without them the window says what is missing.
  The components of an element are averaged first, and the invariant is that of the mean, unless the largest or the
  smallest at the integration points is asked for. A ratio has no number where the equivalent stress is less than a
  millionth of the largest component. Where a field has both xy and yx, or another such pair, and they differ by more
  than 1/10000 of the largest component, it has no invariants there, whatever its measure is called.
- `recovery.rs` makes values at nodes from those at integration points: superconvergent patch recovery, see below.
- `deformed.rs` has the deformed shape of the picture. A field moves the nodes when it has the quantity `displacement`, or
  when it names no quantity and the user picks it. The window gets how far each drawn corner moves, in the unit of the mesh,
  and multiplies it by the factor, so another factor reads nothing. Surfaces, cuts and analyses keep the places of the run.
  A step in which a drawn corner has no number is drawn without deformation, because a part that moves only here and there would mislead. So is one
  whose displacement cannot be read, with the reason in the text; Blender draws nothing then.
- `open.rs` has the commands of the window and keeps the surfaces of the last two runs. The window sends the
  version of the index with every question, so numbers of a newer writing never reach an old picture. A running program writes
  the index again for each step. When it has the same steps and more, and no file that it named is newer than the index was, the
  picture and the work on it go on with the steps that were there. Showing the results again has all steps.

### An index for a run without one

`older/mod.rs` recognises an output by its files: a `manifest.json` with the format `raw-f32-le` (TiFEM), `_chunks/step_*`
(TiFFT and TiPF), or `t*/meta.json` with the format `raw-voxel-v1`. It reads heads and sizes only, except the type of each element, the
first thousand cells of a strain on a grid, a stress or strain up to its first number that is not zero, a hundred elements of the
last step where `strain.rs` needs them, and for a small mesh its elements. The new index must pass `Results::read` before it is
written. It is written under another name and then linked to `view.json`, which fails when there is one already.

- In the results folder the index goes beside the arrays. For runs in added folders, for frozen runs, and where the file cannot
  be written, it goes to `result-indexes/` in the data folder of Studio, named by a hash of the folder of the run. Its file
  names then start in the folder of the run. So a copy of a run stays the same as its original.
- Added folders are in `settings.toml` and not in the results folder, because a note in a copied run could name any folder.
  The identifier of such a run is its full path. It counts only for an added folder and the folders right in it.
- `quantity`, `measure`, `shear` and `point_order` are named only where every version of the solver that can have written the files
  means the same, or where the numbers show which one it was: `strain.rs` compares the strain with the displacements, as `fits.rs` does
  for forces; both use `view/strain.rs`. `measures` and
  `name_voxels` say why. A new claim needs the same care: invariants are computed from it.
- `facts.rs` names static or dynamic, the formulation and the materials from `config.yaml`, and `name_motion` the fields that forces
  and energies need. A material counts only when all parts of its card are known here, and a key that is left out only when the
  version that ran is known to have it. The configuration names no units, so its constants have none: they are in those of the
  stress. TiFEM writes no internal forces and no masses, so none are named.
- `config.rs` reads single values of `config.yaml`. A text that it cannot read in one way only has no value.
- `abaqus.rs` reads sets from a mesh file. They count only when the elements in the file are those of `conn.bin` and its nodes,
  times `mesh.scale_factor`, those of `X0.bin`. The error allowed is two units in the last place of a 32-bit number as large as the
  largest coordinate.
- `config.rs` turns mappings in braces into blocks first, also when they go over several lines.
- The mesh file is looked for in the run and, when `output.directory` is the end of the path of the output, below the folder that
  is left without that end: there the run was started. The name must be a plain relative one, and no link may lead out of that folder.
- Any other mesh file outside the run is opened only after the user has chosen it in the dialog of the system. The window never sends a
  path. The configuration may name a file on a server, so the dialog starts in its folder only below the home folder.
  The index keeps the sets, and in `sets_from` the name of the file and the SHA-256 of `X0.bin` and `conn.bin`. A new index
  takes them over while that sum is the same.
- An index of Studio starts with `check`, the SHA-256 of the text after it. `replace` needs `made_by` and this sum to be right, so
  an index of a solver, or one with a unit that somebody added, stays. The new index is written beside the old one and renamed over it.
  The offer compares the text of a new index with the old one, so a change in what Studio writes is news too.
- An index apart is found by the path of its run, so it has in `run` the lengths and times of files that a run writes once. When
  these differ, another run is there: the index does not count, for a view that is open either. An index beside its run has no `run`,
  because the times change when both are copied.
- `seen` has the names of the steps and the times of the heads and the configuration. While they and the version of Studio are the same, the offer is
  answered from it, without a look at each field. It is left out when a file was not complete. While you change what an index says, remove the
  index to see the new one.
- Selecting a run ends the look at the one before it.
- Components are named only for the fields in `VECTORS` and `TENSORS`. Three numbers of any other field can be three phases.
- Regions and node sets have no files of their own, so the index holds them: an array may have `numbers`, of the type
  `int64`, in place of `file`.

To see the index of a run without writing it, from `src-tauri/` (`NW_MESH_FILE` can name a mesh file outside the run):

```bash
NW_OLDER_RUN=<folder of the run> cargo test --lib an_older_run -- --ignored --nocapture
```

### Recovered values

Recovery follows Zienkiewicz and Zhu (1992). For each node a function is fitted to the points of the elements around it
that have the same number in `element_region` and are not eroded in the step.

- The function has the order of the elements, as in that paper: linear for 4 node tetrahedra and 8 node hexahedra,
  quadratic for 10 node tetrahedra and 20 node hexahedra. For the last two, errors inside the mesh fall more than
  ten times with elements of half the size, against about three times with a linear fit. All 27 points of a
  hexahedron are used; they gave the same errors as 8. Where kinds meet at a node the fit is linear, because the values
  of the simpler kind are no better than that.
- A fit holds when the points are not in a plane, or for a quadratic one in too few layers, and errors of the points
  do not grow to more than twice their size. For tetrahedra this limit is lower, because their points are less exact.
- Where the full fit does not hold, the node takes the mean of what the fits of its neighbours give at its place, with the
  same limit. Neighbours share an element of the region. If there are none, a linear fit takes the place of a
  quadratic one, and the mean of the points comes last. With 8 points in a 20 node hexahedron, or with one point in an
  8 node one, all nodes on the outside depend on their neighbours.
- A node on the outside of a mesh of 4 node tetrahedra also takes the fits of its neighbours, though its own may hold. The
  points lie to one side of it, their errors do not cancel, and its own fit was further from the truth than the plain mean.
  Only where no neighbour has points on all sides, as in a plate of one layer, does the node keep its own fit.
- A neighbour with a missing number among its points does not lend. When none is left, the node takes its own points. The
  window then still names the neighbours as the source, because it counts the sources from the mesh alone.
- A node between corners is never drawn. When it is asked for, it takes the fits at the two ends of its edge, or those of
  all corners around it when only they are quadratic.
- Where the elements would allow quadratic fits but the neighbours have only linear ones, the node counts both as one with
  the fits of neighbours and as one with a linear fit.
- Only nodes of the drawn faces are computed, and their neighbours where they are needed. More than 5 million elements
  with a linear fit, or 2 million with a quadratic one, are not kept: that is 1 GB for a stress. Without room for the
  neighbours, only drawn nodes lend to each other. Without room for the drawn nodes there are no recovered values.
- The part of the fits that depends on the mesh is kept between steps. All components are recovered before an equivalent
  stress is made of them.

The tests in `view/tests/kinds.rs` measure the errors with slopes of a smooth function that is known only at the nodes,
which have errors like those of a solution. At the outside, 8 node hexahedra with 8 points and 4 node tetrahedra
converge more slowly than inside.

`src-tauri/src/elements/` knows the kinds of elements by VTK's numbers: nodes, faces, shape functions, and the
places, weights and order of the integration points. Each kind and number of points has one order, the one of
TiFEM. An entry of `mesh.cells` whose points are in another order must say so with `point_order`.
A name that begins with `own-` says that none of the known orders fits. It is final, so Studio offers no order and gives no forces. The names are in
`RULES`, for example `hex8-gauss-2x2x2-x-first`. With a name that Studio does not know the results are still
shown, but the places of the points count as unknown, so nothing is recovered from them. A name stands for one number
of points: with one for 8 points, a field with 1 point can still be recovered, because one point has only one order. With
one for 1 point, a field with 8 points cannot. Each entry can have an order of its own.

TiFEM writes hexahedra with 8 and 20 nodes, tetrahedra with 4 and 10 nodes, and wedges with 6 nodes, and no other type.
Wedges run only with a table of an installed element, which brings its points. So a wedge has no usual order: a run must
name it, or the user is asked for forces, and without a name nothing is recovered. Two names are known, for three points
in the triangle on two heights: `wedge6-gauss-3x2-corners-012` and `wedge6-gauss-3x2-corners-021`. The numbers are the
corners near which the points of a triangle lie. VTK counts the nodes of a triangle the other way round since version
9.7, and the same points of a table then have the other name. When Studio makes the index of a run with a table, it takes
the name from the shape functions in `manifest.json`, which belong to the nodes in the order of the file. Volumes,
shares and J do not need the order of the nodes: the sign of the determinant is left out.

`src-tauri/src/elements/solver.json` has the nodes, points and weights of TiFEM's elements and of two element tables as
numbers, and a test compares Studio's own with them line by line.

In the window, `src/workflows/result_view.ts` is the panel with its controls and texts, and
`src/workflows/result_picture.ts` draws. Only the second one knows vtk.js. It is loaded with the first picture.
`src/workflows/result_shape.ts` has the controls of the deformed shape and the words for it in the captions. The faces keep
their nodes and get other places, so clicks, the marked place, a selection and cracks are where the picture shows them.
What an analysis draws inside of the part names its faces (`of` in `Inside`), so that these can be moved too.

`src/workflows/result_saving.ts` saves pictures. A series goes through the steps in the view itself, so that it has the
same cut and leaves out the same as the screen, and then shows the first view again. Without colours set by the user it
goes through the steps twice, because the range over all steps must be known before the first picture.
`src/workflows/result_sheet.ts` draws the scale and the caption, which are HTML in the window, beside the picture.
`src-tauri/src/pictures.rs` asks for the place and writes the files. The window knows the place only by a number. A file
is replaced only when the dialog has asked about it; a series takes a name that is free in the folder.

## Analysis of results

`src-tauri/src/analysis/` computes numbers from the results of a run. Nothing there branches on an application. Two types
go through all analyses, and a new analysis should use both:

- `Selection` in `selection.rs` says what a number is taken over. It is a list of changes, each adding or removing what a
  rule chooses, or inverting. `Opened::selected` evaluates it to a mark for each node or element, and keeps the last
  answer. A rule for nodes also chooses the elements that have one of them, and the other way round. A cell of a grid is
  an element with the number `(x * ny + y) * nz + z`.
- `Series` in `series.rs` is a table with named columns and units, one row for each step, a status and notes. `note`
  adds something that one has to know, `doubt` something that makes the result an estimate. A missing input is an error
  with the reason, or an empty cell, never a zero. The csv file has all of it, and gives it back when it is read again.
  Other files get the status "from a file", with a note on the signs that were taken for decimals and between columns.

`job.rs` runs one work at a time in the background, on a copy of the run that is apart from the picture. `over_steps` goes
through the steps, or `over_some` through chosen ones, tells the window each row, and turns steps without the field,
unreadable steps and a stop into notes. All analyses share it, so there is one stop.
`curves.rs` makes the values over time. It reads the places one by one when they are few and whole fields otherwise, and
keeps one number for each node or element. Means over elements weigh each integration point with its volume: that of
`point_volumes`, else from the shape of the element and its `point_order`. Where neither is known the points count the
same, and the result is an estimate. The picture and the value at a place use `point_volumes` only. `values.rs` has what
the analyses read of a run and compares with a limit, `body.rs` the volume and slopes at the integration points.
`commands.rs` has the commands of the window.

### Cracks

`cracks.rs` finds connected elements that are damaged, and measures those that are long enough. `solid.rs` knows which
elements share a face, an edge or a corner, and names the sides of the part: its ends along x, y and z, and notches,
holes, voids and slits by the shape of the faces between them. A cell of a grid is an element with eight corners there, so
the rest does not tell a grid from a mesh. `paths.rs` measures length, `crack_tables.rs` has the definitions and lists that
people read, and `follow.rs` goes through all steps.

- Damaged is an element that is beyond the limit, at any, all, or in the mean of its points, or that is eroded. Eroded
  elements of earlier steps stay damaged, also when the field has no number there any more. A value that equals the
  limit in seven digits is not beyond it, as in all analyses (`Limit` in `values.rs`).
- Length is the longest of the shortest ways through the crack, over shared nodes, after it was pulled straight inside the
  crack. A crack is long enough when this way goes through as many elements as the user says. The farthest two elements are
  found with a few searches, not from all pairs, so a crack with loops can have a slightly longer way.
- A way goes along one side of a loop only. When a loop takes up more than a third of the way, as in a ring around a bar,
  the crack counts as closed and has no length and no tips. With a smaller loop, as long as the shortest crack or more,
  there is no length with branches.
- A branch is found by going through the elements from the far end back: it begins as a group of its own and ends where it
  meets one that reaches farther.
- Area is that of the middle surface. The faces on one side of a plane through a closed body add up, as vectors, to the
  section there, whatever steps they have. This is done for pieces of six elements. A piece with several sheets or
  branches is divided further. Faces on the outside of the part count as a side of the crack when they lie along it, so a
  crack on a plane of symmetry has its whole area.
- A crack cuts the part when the elements around it fall in two groups with 1 % of the volume or more each, while all other
  cracks count as healed. `separating` finds this for all cracks in one search through the graph of cracks and parts.
- From step to step a crack keeps its name in the group that has most of its elements. Of several that join, the one with
  the most elements in the group keeps its name.
- With a direction of growth, the extension is how much farther the crack reaches that way than in its first step.
  Without one it is the longest way from any element of the first step, so growth along the front and in thickness counts
  too, and there is none after another crack has joined. The names of the columns say which one it is.
- `Crack::doubts` and `Cracks::doubts` are sentences on what can make the numbers mislead. They stand in the summary of the
  window and in the notes of the tables.

For another analysis, such as a resistance curve, `follow` gives a `Series` for each crack; the row has the step and the
time. For a crack through the thickness take `mean extension over a front of …`, which needs the width of the front, or
`mean length over a front of …`, which has no zero of its own. `extension along …` is that of the farthest place of the
front, which is more than the mean when the crack tunnels. Do not take `extension to any side`. All of them count from
the first step in which the crack was long enough, except for the mean length, which has the whole area.

Errors of the test cases, on cracks 30 to 118 long and an element size of 0.5 or 1: the length is right within two
elements for hexahedra and voxels, mostly too long by about one. With tetrahedra it was 2 % too short along an arc.
The area is right within 5 % for bands one element thick of hexahedra and voxels, 8 % for three elements, and 15 % for
tetrahedra. It is mostly too large, by up to the thickness at the tips. With branches of one element that lie two to six
elements apart it was up to 3 % too small for hexahedra, and up to 10 % for tetrahedra. See `tests/cracks.rs`, which
prints the table:

```bash
cargo test --lib tests::cracks -- --nocapture
```

In a release build, one step of a mesh of a million hexahedra took about half a second, and finding out once which
elements touch about 2 seconds. `cracks_in_a_million_elements` measures it. With damage at random it took 2 seconds for
a layer with 12,500 cracks and 12 seconds for a block with one porous group of 600,000 elements
(`random_damage_in_a_million_elements`, 2 threads). `find` asks `go_on` every few thousand elements whether it has to
end. By the sizes of the arrays, 30 million elements need about 3 GB, and the same again while cracks are followed over
all steps, which has a copy of its own.

### Forces and energies

Both start from the stress at the integration points. The mechanics work on a `Body`, elements with their integration
points in memory; `load.rs` reads one from a run, in blocks when only a sum is wanted. Places are read with all digits of
the file here, not in 32 bits as for the picture, because a check of forces sees the difference.

- `question.rs` has what the window asks: a `Question` with selections of nodes and of elements, the steps, and what the
  user says about the run (`Given`). `facts` says before the work what is missing for it, `size` how much it reads, and
  `answer` gives the `Series`. A step whose files are not complete is left out and named.
- `asks.rs` turns what the run does not say into questions for the user: units, what a field is, static or dynamic,
  constants. An open question never has an answer filled in. When only one field can be a quantity, the window offers it as a button. One that the user has answered stays, so that the answer can be
  changed. Corrections are for what the run does say, the measure of the stress, the order of its points and the units of length. The window
  offers them when forces do not balance or are refused, and then in both sections, because an answer counts in both.
- `inputs.rs` finds the fields and constants. What the user gives with the question goes before what the index says,
  constant by constant. Only the order of the integration points is taken from the run first, unless the user corrects it:
  an answer is for the elements without a name. Nothing is guessed: a missing input is a sentence, and no number. A constant
  that cannot be right counts as missing. A table names all that the user has said.
- `nodal.rs` has the forces of elements. A Cauchy stress is integrated over the deformed body, a small strain or first
  Piola-Kirchhoff stress over the undeformed one. The force of the sum is the one that acts on the body from outside.
- `forces.rs` sums them over chosen nodes, or over the nodes beyond a plane. Because each element is in balance by itself,
  the second is the force through the plane. In a deformed body the normal and the point of the moment move with the
  elements that the plane cuts.
- `energies.rs` has kinetic and stored energy, internal, plastic and external work. An element that is eroded in one of two
  steps gives no work between them. The balance counts from the first chosen step when the body has a velocity, because
  nobody has said how fast it was before. Stored energy with a Cauchy stress is that of the second Piola-Kirchhoff stress over the undeformed
  body where the law is elastic, and is compared with the work density of the run.
- `solver_tables.rs` reads the tables that a solver writes for every step, energies and forces on node sets. A last line without
  an end is left out, because a number can be cut in it; rows that a restarted run writes again replace the earlier ones; other rows that cannot
  be read are counted. The window gets at most about 2000 rows, always with the peaks and the saved steps. Work below a force against a
  displacement is summed before that. `compare` puts the numbers of Studio beside those of the solver (`compared` in a
  `Series`). A difference above 1 % also stands beside the status, but only where both must be the same. A table names no units. They follow from
  the answer for the whole run, or from the units of length and stress when these two belong to one system that programs use (`unit_of_table`).
  With m and MPa, for one, the forces could be in N or in MN, so nothing is compared.
- `fits.rs` compares the strain that the run has stored with other inputs, see below.
- `orders.rs` tries the other orders of the integration points, see below.
- `mass.rs` lumps the mass of elements at their nodes as TiFEM does, and `units.rs` brings units to the SI. When a unit is
  missing, the numbers that need it are not converted and have no unit. A sum of terms with different units, as a force from
  stress and one from mass, then needs known units that fit together. Otherwise the missing one is named, without a number.
  Stored energy divides the stress by the modulus, so either both units are known or none.

A wrong order of the integration points, a wrong shape or two units of length still give forces that look right, and a sum
over a support may not show it. So the force left at nodes without a load is computed too. For each node the slopes of the
shape functions also give the part of the outside of the body that belongs to it. Inside it is zero, and the whole force must
vanish. On the outside only the part along the surface must, because of supports and pressure. At an edge only the part along
it must, and corners are not looked at; `outline.rs` has the faces that meet there. Nodes with less than 1e-3 of the largest
forces are left out too, so that a part without stress does not hide an error. When a quarter of the other nodes or more keep
over 1e-4 of the forces of the elements there, the result is marked as not balanced. If they do not with the stress taken as
small strain, a note says so: some runs name a stress as Cauchy and do not follow the deformation. With fewer than 8 such nodes there is no
check. Every chosen step is checked, and the notes name those that fail. A step without any force does not count, and one
whose rest is below 1e-4 of the largest forces of all steps is only named. If only another known order of the points balances,
no force is given, and energies name that order. When the stress does not change along one direction, as in bending, a wrong
order can balance too and give another moment. So each other order is tried until a step shows that it is wrong. If it
balances and gives other numbers, the table says so, and without a name in the run the forces are an estimate. In a `Series` the status is `Balanced`, `NotBalanced` or `Unchecked`; each column can have one of its own,
and the table has the worst. `reasons` are the notes that explain it, which the window shows without a click. That both sides of a plane have opposite forces is true for any stress, and is no check.

A balance shows neither a wrong length unit nor wrong constants, because both change all numbers alike. The strain does, so
`fits.rs` reads it in some elements of up to three of the chosen steps: the last, the middle and the first. For lengths the same
three of the whole run count too.

- Lengths: the strain must be that of the displacement over the mesh, as a small strain or that of Green and Lagrange. When it is
  not, but would be with a displacement that is a power of ten larger or smaller, there are no numbers, and the error names the
  units that fit. A strain of nearly the right size, such as another measure or one that has turned with the body, never leads to
  that. Neither does a strain that is far from the displacement in another step, because some runs have added it up over the steps.
  A factor of 100 can also be a strain in percent, so then the status is `Unchecked`. When nothing can be said and the user
  has given the unit of the mesh, the reason stands beside the numbers.
- Constants: in points without plastic strain the stress is compared with the law of elasticity, region by region. When it is more
  than 5 % off, the constants that fit best are found by least squares from the changes of stress and strain, without their means.
  They are named only when the strain shows both and the whole stress follows from them to 1 %. With a stress from before the first
  step it does not. They are a hint and never an answer. When the run does not name the kind of its shear, the displacement
  decides it, and when that cannot either and the kind matters, a note says that the constants were not checked.
- Stored energy that grows by more than 20 % above the internal work, and by more than three times the change with every second step
  left out, is `NotBalanced`. For a material that yields this needs three steps, because the work between two steps depends on the
  way. When the constants fit the strain, only what is not recoverable is marked, and the reason names the work. The same holds for
  a stress on the deformed body when more than 5 % of the strain is not linear in the displacement: where a body turns, the work
  between two steps is wrong, also without flow.

Where the run names the fields `internal_force`, `nodal_mass`, `work_density` and `plastic_work_density`, these go first. The nodal
force has the sign of the force from outside in a static run; in a dynamic run mass times acceleration is added to it. The table
of reactions of TiFEM holds this less the loads from outside, so it is the force of supports only and zero at nodes that are only loaded.
`solver_tables.rs` says so when a set moves without a force, and the comparison of the two forces on a node set is never taken as an error. A work density counts every step and is for a volume before any displacement, so its
integral is right however few steps are saved. The sum over the saved steps stays in the table. A force on nodes is computed from the
stress too, and when both agree in every step the status is `Checked`; with a step that has no stress it is that of the balance. A work
density that is missing or cut short in a step gives no work there in any region.

The index can say what these analyses need. All of it may be missing (`src-tauri/src/view/facts.rs`). What Studio cannot read
there, as a word of a newer solver, stops only the analysis that needs it; the run still opens:

```json
{
  "analysis": "dynamic",
  "mesh": {
    "length_unit": "mm",
    "cells": [{"vtk_type": 12, "formulation": {"integration": "full", "hourglass_control": false, "f_bar": false}}],
    "materials": [{"region": 1, "name": "steel", "density": 7850, "density_unit": "kg/m^3",
      "youngs_modulus": 210, "modulus_unit": "GPa", "poissons_ratio": 0.3, "law": "von_mises",
      "is_anisotropic": false, "is_variable": false, "has_equation_of_state": false, "has_damage": false,
      "has_kinematic_hardening": false}]
  }
}
```

A solver of NumerixWeave says the same in `regions` and `run`, and names its tables:

```json
{
  "regions": [
    {"id": 0, "material": 0, "kind": "elastic-plastic", "model": "JohnsonCook", "E": 2e11, "nu": 0.3, "eos": false, "criterion": "von Mises"},
    {"id": 1, "material": 1, "kind": "elastic", "model": "Elastic", "E": 2e11, "nu": 0.3,
      "damage": {"phi": {"model": "AT2", "length": 0.0015, "Gc": 2700}}}
  ],
  "tables": {"energies": {"file": "energies.csv"}, "reactions": {"file": "reactions.csv"}}
}
```

An elastic-plastic material is von Mises only when `eos` and `criterion` are there and no other `behaviour` is named. Without these keys
its law stays a question. `material` is the number of the material in the case, so regions with the same number are of one material. `damage` has
an entry for each phase field, by the name of the field: its `model`, its `length` in the unit of `points`, and its `Gc` in the units of the run. A field
without a `Gc` above zero is left out. The columns of the tables are those of the application's documentation; `energies` has `step`, `time` and
some of `kinetic`, `internal`, `plastic`, `hourglass`, `eroded`, `external_work`, `constraint_loss`, `time_integration` and
`balance_error`; `reactions` has `<set>_Rx` to `_Rz` and `<set>_ux` to `_uz` for each node set.

- `scale_factor` in `mesh` says that the solver multiplied the coordinates of its mesh file by it. Studio only shows it beside the
  question about the units, because the unit of `points` can be another one than that of the file. The programs of
  NumerixWeave do not write it. Then `open.rs` takes it from the `config.yaml` beside the results, or from one above that names these
  results as its output. Nothing else is taken from there when a run has an index.
- An index of Studio has the names of the element sets in `regions`, as the programs of NumerixWeave write them, and the constants in
  `mesh.materials`. The reader puts both together.
- `quantity` of a field can be `displacement`, `velocity`, `acceleration` or `internal_force` (three numbers at each node),
  `nodal_mass` (one at each node), `equivalent_plastic_strain` or `work_density` (one at each integration point). When several
  fields are named as the same one, the user says which. `internal_force` is the integral of the slopes of the shape functions times the stress, without loads and inertia.
- `measure` of the stress must be `small strain`, `Cauchy` or `first Piola-Kirchhoff`. A run that does not follow the
  deformation of the body must say `small strain`. For the last one, `xy` is the force along x on a face that had its normal
  along y.
- `law` is `elastic`, `elastic_with_damage`, `von_mises`, `porous`, `hill`, `hyperelastic` or `other`. Of the marks, one that is left out means no.
  The second one is linear elastic with a stiffness that falls with the damage, as with a phase field. Like `has_damage` it stops stored
  energy and J of a sharp crack, and only J of a crack without sharp faces takes its constants.
  Only when the user names the law, Studio also asks for kinematic hardening before it gives plastic work.
  A material without `region` is that of the whole mesh.
- An element that the field `eroded` names has no force, mass or energy any more.

To ask a real run without the window, from `src-tauri/`:

```bash
NW_VIEW_RUN=<output folder> \
  NW_QUESTION='{"analysis": {"kind": "node_force"}, "set": {"nodes": [0, 1, 2]}, "steps": [0]}' \
  cargo test --release --lib a_question_about_a_real_run -- --ignored --nocapture
```

In place of `set`, `nodes` and `elements` can have selections as the window sends them. Without `steps` all count.
`a_million_elements` in the same place measures how long a step takes.

### Two runs

`compare.rs` subtracts a number of another run from the same number of the shown one. `with_two_runs` in `view/open.rs` opens
both, and the views keep two runs, so the shown one stays in memory.

- `Pair` finds the same number in both runs: the field, its component by name, and the factor between the units. What differs is refused
  with the reason: the quantity, the measure, the kind of a shear strain, units that do not belong together. What none of them names stands
  beside the numbers.
- What only one run names must be said for the other. `compare::facts` has the questions about both runs, from the same `asks.rs` as those of all
  analyses: the units of the whole run, and which stress it is. `with_answers` in `inputs.rs` puts the answers into the field, so
  the rest of `compare.rs` does not tell them from what the index says. The window keeps the answers for each run and its version (`Answered`), so
  an answer for this run also counts for its energies or its error of the mesh, and one for the other run when that is opened itself.
  Only what no question asks, such as the kind of a shear strain, is left to the box "the same in both".
- A run may add steps while it is read (`while_valid`); a run that starts again ends the comparison.
- A curve of the other run takes the numbers of the selected nodes or elements, not the rule of the selection: a set can have others there, and a
  box has the unit of the shown run. It has the unit that the index of the shown run names, because the curves of that run do not know the
  answers either, and both belong in one chart.
- `partners` puts steps together. By time, each step must be the nearest to the other one in both directions. So a step of a run
  that ended early has one partner and not many, and steps between those of a coarser run have none. No value is made up between steps.
- `Items` are what gets a number: elements, nodes, or for recovered values the sides of nodes where regions meet.
- With the same nodes and elements the numbers at the same items are compared. The places may differ by four times the rounding of
  the coordinates in the files.
- Otherwise `containing.rs` finds the element of the other mesh around a place, with a grid of cells and Newton's method. The value there comes
  from the nodes of that element through its shape functions; for a field at integration points these nodes have recovered values.
  Where nothing can be recovered, the value of the element is taken, and the text says so.
- The number of an element is a mean over it. So the other run is read at 8 points of a hexahedron, 6 of a wedge or 4 of a tetrahedron, and its mean
  is taken with the same weights. With the middle alone, a field that is the same in both runs would differ on a coarse mesh. An element with one
  integration point is read at that point only.
- A place counts as inside up to 1 % of the other element beyond its faces, whatever the size of the own element. At the front of a crack
  a hexahedron can have a face without width. Newton's method does not end there, so a place reached within the rounding is taken.
- A node on a face of a crack, or between two regions, belongs to one side. Of the elements at its place the one is taken that a small step
  to the middle of an element that has the node leads into.
- Elements at one place that take their values from other nodes there are the two faces of a crack (`is_split`). When this body has elements on both
  sides, and the values differ, there is no difference (`Gap::Crack`).
- The boxes around the bodies are compared. Without two named units of length a factor above 9 is refused; other sizes are stated.
- The last comparison is kept in `Opened`. Another cut only reads it again.

The picture ends the colours of these numbers, and of the error of the mesh, where 98 % of the drawn values are reached (`rangeOf` in
`result_view.ts`), unless that is more than half of the largest one. The caption is made from what is drawn, so it also holds for a range
that the user sets and for the one range of a saved series.

Voxel grids are compared cell by cell, and only when they are the same.

`tests/mechanics/compare.rs` checks linear fields between all kinds of elements. They are the same up to rounding, except for bent
elements with 27 points, whose mean over 8 points differs by about 1/100000. A quadratic field differs about four times less with
elements of half the size in the other mesh. Two meshes of a million elements took 5 to 28 seconds for the first picture on a busy computer, and up to 2.5 GB
with the curves. To measure it, or to compare two runs of your own, from `src-tauri/`:

```bash
cargo test --release --lib two_meshes_of_a_million -- --ignored --nocapture
NW_VIEW_RUN=<output folder> NW_OTHER_RUN=<output folder> NW_COMPARE='{"matching": "time"}' \
  cargo test --release --lib two_real_runs -- --ignored --nocapture
```

### Error of the mesh

`mesh_error.rs` estimates the error of the stress after Zienkiewicz and Zhu (1987, 1992): the norm of the difference between the recovered
stress and that of the elements. It is one more kind of `Question`, so constants, units and the measure of the stress are asked as for
energies. `Everywhere` in `view/recovery.rs` has the fits at all nodes.

- The relative error is the norm of the difference by the root of the sum of its square and that of the stress. Eroded elements take no part.
- A run has the stress at the integration points only, and in elements with nodes between their corners some of these are better than the rest
  of the element. So the stress is continued from few points, linearly or as a constant, and both are compared at more points (`places`).
- "Finer" is the norm in an element by the one that it may have when all elements have an equal part of the wanted error, to the power 1/p. p is
  1, or 2 for elements with nodes between their corners.

The test solves a body with a known smooth displacement on uneven meshes, without a solver from outside. The estimate by the true error in the
energy norm, with the number of elements along an edge of the cube:

| element, points | elements along an edge | estimate by the true error |
|---|---|---|
| 8 node hexahedron, 8 | 3, 6 | 1.03, 1.01 |
| 8 node hexahedron, 1 | 4, 8, 16 | 1.005, 1.000, 1.001 |
| 6 node wedge, 6 | 4, 8, 16 | 1.02, 1.01, 1.00 |
| 4 node tetrahedron, 1 | 4, 8, 16 | 0.99, 1.00, 1.00 |
| 20 node hexahedron, 27 | 2, 4, 8 | 0.91, 0.92, 0.97 |
| 20 node hexahedron, 8 | 2, 4, 8 | 1.62, 1.19, 1.17 |
| 10 node tetrahedron, 4 | 2, 4, 8 | 1.04, 1.02, 1.01 |

The numbers for 20 nodes and 8 stored points are the same to 1 % whether the body is solved with 27 points or with 8. In runs of a solver with 8
points, with cracks, the estimate was 1.21 to 1.22 times the true error, so the text names a fifth to a quarter.
With one point in a hexahedron the true error is that of a stress that is constant in each element. Around the tip of a crack with known fields, 10, 20
and 40 elements along the edge gave 0.96, 0.96 and 0.95 for 8 node hexahedra, whose true error was 29, 21 and 15 %, and 1.04, 1.04 and 1.03
for 20 node ones, with 20, 14 and 10 %. So the error there falls only with the root of the size of the elements.

```bash
cargo test --release --lib the_estimate_ -- --ignored --nocapture
```

### J, K and JIc

`fracture/` has the J integral, the stress intensity factors KI, KII and KIII and the T-stress along the front of a sharp
crack in the mesh. `fracture()` takes a `Body`, the fields of one step, the crack and the elastic constants, and reads no
files. Two files beside the folder bring runs and curves to it:

- `sharp_crack.rs` is a further kind of `Question`. `Near` finds the front from the chosen nodes: they are the front, or a face or
  the plane of the crack that ends there. The mesh shows whether it has both faces, the normal of the crack plane when
  the faces at the front lie in one, and the growth when it has both faces. A front in a flat outer face can be that of a half model, which
  only the user can say. `Basis` takes the inputs through the same facts, questions and units as forces and energies. `before`
  names what is missing, what the mesh shows, and the memory and the time, which are rough numbers.
- Only the elements in the rings are kept with their values. The stress of all elements is still read in each step, for the
  check of forces at nodes without a load. When only another order of the points balances, there is no J.
- A step in which elements in the rings are eroded has no numbers. One material must fill the rings, and a border is refused.
  A material that can flow needs its plastic strain, and the work density once it flows.
- `compared.rs` has the only rule for which cracks the method has been compared with solver runs of known solutions. Any other one
  has the status `Trial`, with the ways in which it differs. A crack that is compared has `Computed` at best, because the error of the mesh is
  estimated and not checked, and `Estimate` with any doubt. JQ and JIc take the worst status of their columns.
- `front_error.rs` estimates the part of J that is missing because of the size of the elements: they act as if the front lay 0.29 of
  an element back (8 nodes) or 0.10 (quadratic), and J changes with the length of the crack by about `1 / crack + 2 / room`. It
  goes through all elements to find the crack faces. A crack between two fronts counts with half of its length. A further front shows by the
  nodes that both faces have, or in a half model by nodes that do not open. Elements that are collapsed onto the front or have quarter points
  have no estimate and are on trial.
- Doubts of the steps
  become reasons, each once, with the numbers of the worst step and its name.
- The search for the front is linear in the number of chosen nodes and refuses more than 100,000 as a front. The last one is kept, also
  when it was refused, because the window asks again after each answer.
- `toughness.rs` takes columns of tables in the window. It brings them to mm, N and MPa by the unit of the column or of the user, never
  without one, and matches the rows by their steps, or line by line within one file. The answer is a `Series` with
  `singles` (JQ, JIc, KJIc), `checks`, and the construction as columns, each line in rows of its own. Columns of followed
  cracks are known by the start of their names, which `follow.rs` gives: places and whole sizes are no extension, and an extension
  measured from whole elements has no blunting. Who changes a name there changes it here too.

The quantity `work_density` in `view.json` is the work of the stress since the start, elastic and plastic, for each volume of the body
before the displacement, one number at each integration point.

- `front.rs` puts the nodes of the front in order, tells the side to which the crack grows, and finds rings of elements
  around the front, as the contours of Abaqus. An end of the front lies in an outer face of the body or in a plane of symmetry.
  Fewer rings are used when the next one would touch the outside, another crack or another end of the crack. In a half
  model the displacement shows where the crack ends.
- `integral.rs` has the domain integral for each corner node of the front and each ring. Its head has the
  formula and the sources. The front moves at one node and stays at the neighbours. The movement is constant inside a ring and falls to
  zero across its last layer of elements. J is taken over the undeformed body, so it holds for large deformation. Without a work density
  the energy is half of the second Piola-Kirchhoff stress times the strain of Green and Lagrange, which is that of TiFEM's elastic law, after St. Venant and Kirchhoff.
- `tip.rs` has the known fields around a straight crack tip, which the interaction integral needs.
- `checks.rs` looks for signs that the numbers do not hold: forces left on free nodes, a stress that does not follow from the
  displacement, plastic flow, faces that overlap, J that differs from J of K, and values along the front that rise far above
  their mean. Each becomes a sentence in `doubts`. A mode that changes its sign along the front cancels in the mean, so
  `largest_j` and `largest_k` belong to every result that is shown.
- `resistance.rs` finds JQ and JIc from J against the extension of the crack after ASTM E1820-21, and J of a
  bend or compact specimen from force and displacement. The caller says whether the extension contains the blunting of
  the tip; a torn length does not. It also says when the crack sizes are estimates from the elastic compliance: only then
  the original crack size is fitted, and only then the rules for that fit hold. JIc needs the crack fronts at the start and
  at the end, at the same places, unless the front is the same over the thickness. The input is in mm, N and MPa. Each check says what its failure means: no toughness at all, a JQ that depends
  on the size of the specimen, or a rule of Studio's own. The head lists the section of the standard for each
  rule. J of a test takes E for the elastic displacement, as the standard does, or the modulus of plane strain when
  the caller asks for it.

`tests/mechanics/reference.rs` goes from the raw files of a TiFEM run to the table. `centre_plate/` beside it is one of the runs, with
8 node hexahedra and a crack in the middle of a plate; half of it and its mirror image are made in the test. To compare a folder with more runs, each as
`<case>.yaml`, `meshes/` and `results/<case>/`:

```bash
NW_REFERENCE_RUNS=<folder> cargo test --release --lib runs_with_known_k -- --ignored --nocapture
```

The tests put exact fields on meshes of all elements, turn, scale and move them, and compare with a round crack in
an infinite body. `tests/edge.json`, `tests/rubber.json` and `tests/thick.json` are solutions of another small finite
element program: an edge crack, rubber stretched to 1.5 times its height, and a thick plate where the energy release at each node is
known from moving that node. To measure the time with a million elements, from `src-tauri/`:

```bash
cargo test --release --lib a_large_mesh_with_a_crack -- --ignored --nocapture
```

### J of a crack without sharp faces

A crack of eroded elements, of a phase field or of other damage has no front in the mesh, and the stress near its end means
little. `far_crack.rs` takes J from elements far from there. `cracks.rs` finds the crack, `window.rs` the elements that can be used, and
`fracture/far.rs` has the integral.

**What is computed.** With the energy density `W`, the displacement `u`, the first Piola stress `P`, the growth `g` and a line from one side
of the crack to the other with the normal `n` outward, `F = integral (W n.g - (u_i,k g_k) P_ij n_j) ds`. A shift `q` is one within a
circle around the end of the crack and falls to zero at a second circle. The integral of `(u_i,k g_k) P_ij q,j - W g.grad q`
over the elements between them is the mean of `F` over the lines there. No element within the smaller circle counts. Several pairs of
circles that do not overlap give several values that are independent of each other.

**What stays between the end of the crack and the line.** Without inertia and loads, `F` changes from one line to the next only by:

- Damage that changes along the growth. `W` then depends on the place, and `F` changes by the integral of `W,k g_k` at
  fixed strain. So all of the damage around the end has to be within the smallest circle. Behind the end it stays the same along the crack and
  adds nothing.
- The energy of the crack itself. For a phase field the sum of elastic and surface energy has a flux that is the same for all lines. A line
  that cuts the band behind the end loses `Gc` for each area there, so in equilibrium `F` of the elastic part alone is `Gc`, or that of
  the mesh, which is a little larger. The surface energy ahead of the end goes with the square of the damage and is about 1 % at four
  lengths `l`. So damaged elements must not be cut there, and slightly damaged ones do no harm when `W` is half of their own stress
  times strain and not that of a whole material.
- The faces of the crack. A free face along the growth adds nothing. A face across the growth adds `W n.g`, so a crack that bends, a
  branch or a wide notch must not lie between the circles. The small steps of an inclined crack in a regular mesh cancel: J of cracks at 10
  to 45 degrees was the same at all distances within 0.3 %. A face with a load or contact adds `t.u,k g_k`.
- The band behind the end where the line cuts it. When it is open its stress is zero. A band that still carries load is a part of the
  body, and its damage does not change along the growth. So `F` stays the same only with the band in it. J has it, with half of its own
  stress times strain, and the part is also given apart. A work density of the run also has what the damage has taken up, so damaged
  elements are left out where J needs that field. Near the place where the band starts its damage changes, and `F` is off there.

**What J means then.** It is the energy that flows into the region around the end, for each new area, when the field moves on with the crack.
It is the energy release of the crack when the material outside is elastic and the damaged zone moves steadily.
Before that, while the zone still grows, it is the load on the zone and not what the zone takes up. For a crack
with a notch inside the circles it is that of both together.

**Gc of the case.** An index of NumerixWeave names the Gc of each phase field in `damage` of a region. When the regions of the crack have one value, it is
a column beside J, called "Gc of the case, not computed"; several are only named in the notes. It has no unit in the index, so it is converted when
the units of length and stress are known, as the tables of the solver are.

**The law.** An index of NumerixWeave says `elastic` and has `damage` in the region, which is the same here as `elastic_with_damage`. For both, and for an elastic
material without damage, J from afar takes the energy from the stress and leaves a field `work_density` aside. J of a sharp crack does so only
without damage. Where the material has damage it takes that field, with what the damage has taken up, see below. With plastic flow both need it.
With large deformation an elastic material without damage takes it when the run has it. Without it the table says up to which strain the energy was taken
from the stress, because another elastic law has another energy.

**Damage in the rings of a sharp crack.** While a slit has not grown yet, the damage ahead of it rises with the load and lies in the rings. J with the
work density is then the same for all rings, as for a material that is elastic but not linear, and it is that of the material outside the damage. With half of the stress times the
strain it is not. In the compact specimen with a phase field below, one step before the crack starts: 3.83 to 3.86 kJ/m² with the work density
from 1 to 12.5 mm around the front, and 3.36 to 3.83 without what the damage took up. The two meet where nothing is damaged. The handbook gives 3.32 for this load and the size of
the slit. This is no error: the damaged zone acts like more crack. A crack longer by 1.15 mm, 0.8 `l`, has this J; for the zone of a crack that grows it is about 1.5 `l`.
With nearly no damage, at 1.9 kJ/m², the two differ by 2 %.

**Plastic flow.** Between the circles J needs the work of the stress, and is independent of the distance only while the load grows in
proportion. Behind a growing crack it does not, so the table always says so. Flow within the smallest circle takes energy that is
in J.

**Inertia.** In a dynamic run the energy that crosses a line for each new area is `integral ((W + T) n.g - (u_i,k g_k) P_ij n_j) ds`, with the kinetic
energy `T = rho v_i v_i / 2`. Its divergence is `rho v_i v_i,k g_k - rho a_i u_i,k g_k`, so the domain has two more terms (Nakamura, Shih and Freund, 1985):
`- T g.grad q` between the circles, and `(rho a_i u_i,k g_k - rho v_i v_i,k g_k) q` within. When the field moves on with the crack at the speed `c`,
`v_i = -c u_i,k g_k` and `a_i = -c v_i,k g_k`. The two parts of the second term are then equal at each place and cancel, and `T` between the circles stays.
Near the end of a crack that moves, the field always does this. The accelerations there rise like `r^(-3/2)`, which no
element follows, so elements within three element sizes of the end are left out of the second term. The mean velocity of the whole elements is taken away first, because a motion
of the whole body has nothing to do with the crack. The nodes of broken elements would shift this mean.

Damaged elements add their stress and strain to J, and neither inertia nor kinetic energy, also not to J for growth across the crack. The nodes of broken elements ring: their
accelerations are large and say nothing about the body, while their mass is tiny. In a solver run of a running crack (glass, AT2, `l` of 4 elements, 0.4 of the speed of shear waves) J changed
by 12 to 18 % over the distances with this part, and by 1.7 to 2.0 % without it. Near a side of the part these were 7 and 5.1 %. The table by distance has a column for the load of the
damaged elements and one for what was left out, and from 2 % of J on a sentence says how much that is.

A wide damaged zone has a real mass, and then leaving it out is an error. The measure is the part of the mass within the larger circle that the damaged elements hold, by the integration points that lie there, where more than
2 % of J was left out. In the exact field of a steady crack a band behind the end that moves with the body adds up to -0.11 times this part to J at 0.4 of the speed of shear waves, and -0.2 times at 0.5. So a band with
little mass that seems to add several percent rings, and J is right without it. From a tenth of the mass on, where J can be 2 % too high, the table says so, and above a quarter, where it can be 5 % too high,
there is no J. How fast the damaged elements move is no sign: in the run above they rang and moved less than 3 times as much as the others. A band that J needs also shows in the distances, because its part of the
mass falls with them. `a_band_that_moves_with_a_steady_crack_has_little_of_j` has these numbers for bands with up to 48 % of the mass.

Against the exact field of a steady crack (Freund) J was right within 0.4 % up to half of the speed of shear waves. Without the velocities
it was too high by 2, 4 and 8 % at 0.3, 0.4 and 0.5 of that speed, the same at all distances, and what the mass within adds does not
show it: it is zero there. So without a field of velocities the speed is taken from how far the crack reaches in the steps around, and J is refused
from 0.3 on and has a word on the error from 0.1 on. The index names no unit of the times, so they are taken in the unit of time of the accelerations.
K of a fast crack is not `√(J E')`: from 0.1 on the error is said, and from 0.3 on there is no K. What the mass within adds
may be 10 % of J, because the elements next to the end are not in it.

**Thickness and symmetry.** The circles are cylinders through the whole thickness, so J is the mean over the thickness, also for a front that is
a little curved. Free or held faces at the ends of the thickness add nothing. The crack must go through, and the thickness must be the same
everywhere there. In a half model the plane of symmetry has no shear and does not move along its normal, so it adds nothing either, and J counts twice.

**Outside.** The shift is zero from the larger circle on, so the circles must end before a side of the part, where a load may act, another
region, another crack or the other end of this one. Three element sizes stay free around another end, because the field is steep there,
also when that end lies a little beyond what else ends the circles.

A side of the part never lies within the circles, unless the crack comes out of it: a notch behind the end, connected with the crack and within 20
degrees of the line of growth. Faces of the notch right beside the last elements of the crack count to its end, as when a row along a slit
is eroded up to the end of the slit. A hole beside or ahead of the crack does not move on with it, and with a hole inside J was off by up to 74 %.

The end of a band is blunt, and its rows do not all end at the same place. Its outer elements lie beside the end and not behind it, as a branch does. They count to the end when they
are within 3 elements or 1.5 mean widths of the crack from there, or when they lie between the two side lines of the band. These lines are the narrowest place of the
crack from 3 elements behind the end up to where the whole band is within 20 degrees of the growth. The mean width alone says too little when the crack began thin. Arms
that part leave the lines, or have a gap between them, and then there are no lines. In a half model a gap up to the plane of
symmetry counts too, because the other half has the other arm. A bend leaves the lines too.

`window.rs` finds the room. Damage that is not behind the end pushes the smallest circle out when it lies within 40 % of the largest
distance, and ends the circles otherwise. Where this leaves no room, the elements that have lost stiffness are followed from the end of the crack
over the faces that they share. All that are connected with it belong to the end, also beyond the 40 %, because a phase field fades out around it.
Elements that share only an edge are not connected. This second look goes through all faces of the mesh, in each step that needs it.
Those that whole elements keep apart still end the circles, also when they are as near. An element counts as damaged when it is eroded, beyond the limit of the user, or when its
stress is more than 20 % off from that of its strain with the constants. The last sign needs no name of a damage field.

When there is no room, the text names the first thing that takes it, and where that is. What begins within the reach of the end is a part of the end, so the next thing is named,
unless J would have room before that one.

There is no J, and the reason stands in the table, when

| Sign | Limit |
| --- | --- |
| room for distances | 3 pairs of circles, each 1.5 elements wide, from 3 elements on; the last 1.5 times as far as the first |
| J of the distances, largest less smallest | 5 % |
| what the stress and strain of damaged elements behind the end add, as a part of J | 10 %; from 2 % on it is said |
| the same where J needs the work density of the run and leaves them out | 2 % |
| inertia, without that of damaged elements | 10 % |
| inertia and kinetic energy of damaged elements that J leaves out, from 2 % of J on | 25 % of the mass within the circle; from 10 % on it is said |
| force left on free nodes within the circles | 5 %; from 1 % on it is said |
| what these forces would change in J, as a pressure on the faces does | 5 %; from 1 % on it is said |
| speed of the crack, in a run without velocities | 0.3 of that of shear waves; from 0.1 on it is said |
| the crack and the given growth | 10 degrees; or a turn by their angle, at least 2 degrees, that changes J by 5 % |
| plane of symmetry ahead of the crack | moves by 0.1 % of the displacements |

The growth deserves this care because distances do not show an error in it. For a crack that slides as well as opens, with KII 0.6 times
KI, a growth that is 5 degrees off changed J by 8 %, the same at all distances. `F` for growth across the crack gives this change,
and Studio computes it too. It is never used to split J into modes.

A crack of eroded elements is a slot. With the width `w` across it and the length `a`, J is above that of a sharp crack by about
`(0.2 to 0.3) (w/a) n`, and by `0.1 (w/a) n` with one element across, where `n = d ln J / d ln a`: 1.1 for a short crack inside a part, and 1.7, 3.2, 4.4 and 9 for one from the
edge over 0.2, 0.4, 0.5 and 0.7 of the width. No distance shows it. The table says it with the numbers of the run from `w/a = 0.03` on, and warns from 0.1 on.
J is not corrected, because `n` depends on the part.

K is `√(J E')`. With a part of mode III it is the K of no mode. There is none when damage apart from the crack lies within the circles. The interaction integral for KI and KII is not used. Its known fields have free faces along one line from a sharp tip, and here the tip
is known to an element only and the faces lie apart, so there would be no measure of the error.

The displacement gradient enters less its mean, because a body that has turned has a gradient much larger than its strain, and a small
rest in the balance of the forces would then look like J.

Checked with plates and a solid that a small finite element program outside of this repository solved, with J against known values:

| Case | J / known J | Change over the distances |
| --- | --- | --- |
| edge crack in tension, eroded, one element across, 8, 16 and 32 along | 1.038, 1.022, 1.014 | below 0.1 % |
| the same, two elements across | 1.150, 1.079, 1.042 | 0.1 % |
| square with KI at its edges, eroded crack along the mesh, 41, 81 and 161 elements wide | 0.970, 0.993, 1.005 | below 0.1 % |
| the same, crack at 20, 30 and 45 degrees | 0.976 to 0.978, 0.978 to 1.002, 1.000 to 1.001 | below 0.1 % |
| the same with KII = 0.6 KI, at 0 to 45 degrees | 0.947 to 0.956, 0.971 to 0.990, 0.989 to 0.998 | up to 0.3 % |
| phase field (AT2) that grows, `l` of 2 elements, against `Gc (1 + h / 2l)` | 0.99 to 1.04 | 1 to 4 % |
| the same, `l` of 4 elements | 1.00 to 1.04 | 2 to 3 % |
| band with 1e-5 to 1e-2 of the stiffness, 81 and 161 elements wide, against the change of its energy with the crack | 0.993 to 1.000; none from 1e-3 and 3e-4 on | up to 0.7 % |
| solid with free sides, 6 elements thick, straight and curved front, against the change of its energy with the crack | 0.974, 0.971 | up to 0.2 % |
| plate that flows, up to 6 % of its elements, crack at rest, against the change of its energy | 0.99, 0.99, 0.98, 0.97 | up to 3 % |
| plate that swings, with 4 % of inertia in J | not known | below 0.1 % |

The least numbers of elements that give J, with one eroded element across the crack and J against the handbook:

| Specimen | Least number | J / known J there | With more elements |
| --- | --- | --- | --- |
| edge crack | 8 along the crack, 8 across the ligament | 1.030 (8 and 20), 1.038 (20 and 8), 1.044 (8 and 8) | 1.014 with 32 along |
| centre crack | 12 from end to end, 8 across each ligament | 1.044 (12 and 10) | 1.027 with 20 and 20 |
| compact tension with holes of W/4, a/W 0.45 to 0.6 | 10 for W/2 | 1.012 to 1.038 | 1.001 to 1.018 with 20 |
| the same, a/W 0.7 | 14 for W/2, 8 across the ligament | 1.047 | 1.033 with 20 |
| compact tension without holes, a row eroded ahead of a slit with a/W 0.5, 20 for W/2 | 4 eroded | 1.013 at a/W 0.58 | 1.027 at a/W 0.7 |

A band that carries a part of J above 10 % is refused although this J is right: it is that of the band and not that of an open crack. J of the
band was below that of the eroded crack by about 0.4 times this part, 4.5 % at 12 % and 5.3 % at 14 %. Without the band J was up to 7.9 times too high.

A solver run was compared too: a compact specimen (W = 50 mm, plane strain, static) with a phase field crack (AT2, `Gc` = 2.7 kJ/m², `l` = 1.5 mm)
in elements of 0.5 mm. The crack jumps by 2 mm and then grows slowly from a/W 0.54 to 0.74. J in these 17 steps is 3.16 to 3.19 kJ/m², where `Gc (1 + h / 2l)` is 3.15, and
the work less the stored energy for each new area 3.22. The distances agree within 0.3 to 2.2 %. Without the load of the band they agreed within 0.3 to 4.2 %, and
eight of the steps had no J with a limit of 2 % for it. The place where the field passes 0.95 lies about `1.5 l` behind the tip that the load sees, so a formula
for the specimen gives 1.7 to 2.2 kJ/m² with it. `growing_cracks_of_a_solver` repeats this.

Eleven more solver runs with a known energy release followed. All were static, linear elastic, with small strain, in plane strain, opened without
shear, with hexahedra of 8 nodes and 8 points. The limits were set before: 5 % in every run, and nearer with the finer mesh.

| Run | J against the known energy release |
| --- | --- |
| centre crack in a plate of 80 x 120 mm, eroded, one element wide, 16 and 18 elements long | -0.07 %, -0.05 % |
| the same with elements of half the size | +0.03 %, +0.03 % |
| compact tension, W = 50 mm, a/W 0.5 and 0.56, eroded, one element wide, 16 and 18 elements long | -1.03 %, -0.79 % |
| the same with elements of half the size | -0.98 %, -0.75 % |
| compact tension, phase field AT2, `l/h` = 6, 17 steps of slow growth | -1.5 to -0.2 % |
| the run above: the same with `l/h` = 3 | -1.7 to -0.8 % |
| compact tension, phase field AT1, `l/h` = 3, 27 steps | -0.8 to -0.4 % |
| bend bar, height 50 mm, span 200 mm, a = 30 mm, phase field AT2, `l/h` = 3, 9 steps | +1.3 to +2.0 %; none later, for want of room |

For an eroded crack the reference is the change of the elastic energy with the length, and for a phase field the energy that went into the crack
for each new area. **No solver eroded the elements of the first eight runs.** The crack was a region with 1e-9 of the stiffness, and a script added the
marks "eroded" to the results.

`cargo test --release --lib j_from_afar_in_a_million_elements -- --ignored --nocapture` says how long a step takes in a large mesh: about 1 second, 0.1 of it for the
search for the room.

**The status.** `compared.rs` holds what these runs cover, and the first sentence of the table names each way in which a run
differs. Without any, J is an estimate, and never better: Studio cannot see whether a crack grows steadily, and a slot is not a sharp crack.
With one of them it is on trial:

| What keeps J on trial | How Studio knows |
| --- | --- |
| a dynamic run, also one with little inertia | the run, or the user |
| large strain | the measure of the stress, or the deformation that the run names |
| a law other than linear elastic, with or without damage | the law of each region that J is taken from |
| plastic flow | a plastic strain above zero at or within the distances of J |
| the work density of the run in place of half of the stress times the strain | what J takes |
| no elastic constants | the material |
| plane stress | the answer of the user, or a stress along the front that is more than 10 % off from that in plane strain, above or below |
| other elements anywhere in the mesh | the type of the elements and the number of points |
| a half model | the crack lies in an outer face |
| shear, or a crack that is pressed shut | the sides of the crack slide by more than 10 % of their opening |
| an eroded crack more than one element wide | its width up to the largest distance, see below |
| erosion together with other damage | the law, or eroded elements in a crack that was found with a field |
| damage that is neither eroded nor a phase field AT1 or AT2 | the case names the field and its model |
| a phase field with fewer than 3 elements over its length `l`, or without one | `length` in the index, and the elements near the end of the crack |
| other damage within the smallest distance | the marks |
| no load in any step | J is zero |

A step with less than 1e-4 of the largest J, 1 % of the load, is left out for shear and for plane strain, because these show only under a load. All
else counts in every step. A worse status from the balance of the forces stays.

**The limits.** The stress along the front is off by the root of the mean square of its difference from plane strain, over all whole elements
within the largest distance, as a part of the stress in plane strain. So what is above in one place and below in another does not cancel. A phase field that takes the
stiffness only in tension is about 1 % off by itself.

The width of an eroded crack is a number of elements. A hexahedron counts over the line between the middles of its faces along the crack. Neighbours in a row share the ends of
these lines, so a row counts as one, whatever the height and the distortion of its elements. The mean is taken over
4 lengths of an element, from the beginning or up to the end of each one, and the widest such place up to the largest distance counts. From 1.4 on the crack is wider than one
element. A row that goes up by one element has 1.25 there when the elements are equally long, and more beside shorter ones.

`l` is compared with the longest edge, across the front, of the elements of which a part is within `l` from the end of the crack, taken as
the box around the element along the axes of the crack. These count also where they lie beyond the distances of J. Each element is compared with the `l` of its own region, or with the smallest `l` of the
regions of J where its own names none, and the smallest ratio counts.
Below 2.97 elements J is on trial; 1 % is for rounding. More than 6, the most in the runs, does no harm. Larger elements farther away do not count, and neither does
the length of the elements along the front: with a straight front nothing changes in that direction.

The change of J with the direction of the growth is no measure of shear. It is `-2 KI KII / E'`, which is zero for shear alone too, and it does not
have mode III. So `far::apart` compares the two sides of the crack behind its end. It follows the displacement of each element
to the line of the crack with its own gradient, because a turn of the body would look like a slide otherwise. Damage can leave elements on the two sides
that lie at different distances from the end, and a turn would then look like an opening. So the middle of an element counts only where
an element of the other side covers the same place, as far behind the end and as far from the line of the crack. Where there is none, nobody can see the shear, and J stays on trial. At the limit of 10 % KII is about a tenth of KI
and has 1 % of J, and a growth that is 2 degrees off changes J by 0.7 %.

A half model stays on trial although `a_half_model_has_the_j_of_the_whole_one`: one eroded element there is two in the whole body, which no run had, and
no test compares a phase field in a half model.

**Regions.** The constants are those around the end of the crack in the step in which it was chosen. When it touches several regions there, they must be of one material, or there is no J.
That step says only which material it must be. J may be taken from the regions at the end of the crack in the step at hand, and from those that it has gone through by then,
so a step has the same J whichever step the crack was chosen in. The region of the eroded elements says nothing when it has
constants of its own. When the crack grows into another region of the same material, J goes on, and no region of that material that the crack has gone through
ends the distances later. With another material there is no J from that step on, and the
table says so. Two regions are of the same material when the index has the same `material` for both, or one material for the whole mesh, or when both laws are linear
elastic, with or without damage, with the same known constants, up to 1e-9 for the rounding of units. Constants that nobody knows are not the same, and those of a metal do not say when it flows. A region
ahead of the crack ends the distances also when it is of the same material. An eroded crack has a J there when it is chosen in such a step. One that is found with a field lies in both regions, and has none.

Slots and holes, solved in the tests. J of the slots is compared with the handbook, that near holes with the change of the energy with the crack:

| Case | J / known J |
| --- | --- |
| slot of 10 elements along, 1 and 3 across, over 0.5 of the width | 1.04, 1.28 |
| slot of 10 along, 2 across, over 0.4 | 1.12 |
| slot of 32 along, 1 and 3 across, over 0.4 | 1.01, 1.07 |
| 32 along, no hole | 1.00 |
| hole with a radius of 4.3 elements, 4 behind the end and 7 beside the crack | none, no room |
| hole with a radius of 3.3 elements, 8 ahead | none, no room |
| hole 20 behind and 12 beside, or 20 beside | 1.00, 1.00 |

`tests/mechanics/far_crack.rs` solves plates of its own and has the refused cases too. It prints the last table, from `src-tauri/`:

```bash
cargo test --release --lib slots_and_holes -- --ignored --nocapture
```

### In the window

`src/workflows/analysis_panel.ts` holds one section for each analysis, `analysis_selection.ts`,
`analysis_curves.ts`, `analysis_compare.ts`, `analysis_forces.ts`, `analysis_energies.ts`, `analysis_mesh_error.ts`, `analysis_cracks.ts`, `analysis_far_crack.ts`, `analysis_sharp_crack.ts` and `analysis_toughness.ts`. Forces, energies, the error of the mesh and both sections for J share
`analysis_question.ts`, which looks up the facts, runs the work and names what is missing, and `analysis_given.ts`, which
keeps the answers of the user for all of them. Their tables go to the curves with `show`, and `src/ui/line_chart.ts` draws charts as SVG. A chart has one unit; curves
with another one get a chart of their own, and so does each JIc with its construction. Six curves fit in a chart. A table whose
title is already there gets a number behind it.

A section can draw numbers of its own in place of the field: it gives an `Instead` to `drawInstead`. The view asks it for the
numbers of each step and cut, and for the title, the unit and the sentences that belong to them, so saved pictures have these too. One section
at a time does it. Blender draws fields only, so it is hidden meanwhile.

To compare with another program, print the curves of all fields of a run as tables, from `src-tauri/`:

```bash
NW_VIEW_RUN=<output folder> cargo test --lib curves_of_a_real_run -- --ignored --nocapture
```

The same for cracks, with the question that the window would ask:

```bash
NW_VIEW_RUN=<output folder> NW_CRACKS='{"damage": "eroded", "least": 5, "window": 5}' \
  cargo test --lib cracks_of_a_real_run -- --ignored --nocapture
```

## Render with Blender

`src/workflows/result_blender.ts` is "Render with Blender". It sends what the window shows: the field, the cut, the
deformed shape, the camera, the colours and a title. A step that cannot be deformed says so beside its time. `src-tauri/src/blender.rs` finds Blender and the folder of NW Blender, starts its script
`render_preset.py`, and reads the lines that begin with `NW_RENDER `. `src-tauri/src/view/blender_cache.rs` writes the
faces in the format that NW Blender calls a scalar cache: a manifest and one NPZ file for each step. Each step has
faces of its own, because eroded elements change them. Each face has corners of its own, so raw values stay flat. The
part and the camera are moved to the origin and scaled to one size, because Blender cannot draw texts for a tiny part or
places far from the origin. For lines between elements the files also name the sides of the triangles that are edges of
elements; an older NW Blender refuses such files, so Studio looks into its script before it offers the lines.
Blender works in a temporary folder only. Studio moves each finished file to the chosen place, so the
rules of `pictures.rs` hold, and removes the folder at the end, also after a stop or a failure. One drawing runs at a
time, and closing the results stops it.

"Cutaway of two limits" uses the preset of NW Blender for a shear and spall cutaway. `src-tauri/src/view/blender_layers.rs`
writes its format, a `layers.json` and one NPZ file for each step with the outside of three sets of elements. The value of an
element is its raw mean, and that of a field at nodes the mean over its nodes, as for cracks. Each step has a caption of its
own with the step, its time, the eroded elements, both numbers with limits and units, and what the colours mean. The sharp
edges of the whole part are the outline, which NW Blender does not cut. The request names the cut by its axis, its place and
the side that is kept. An NW Blender from before these keys always writes a limit of 0.75 into the picture, so Studio looks
into its script before it offers the cutaway.

To try it with a real Blender, from `src-tauri/`:

```bash
NW_VIEW_RUN=<output folder> NW_BLENDER=<program> NW_BLENDER_FOLDER=<folder of NW Blender> \
  NW_PICTURES=<empty folder> cargo test --lib a_real_blender_draws_stress -- --ignored --nocapture
```

`a_real_blender_draws_a_cutaway` takes the question of the window, without the place, as JSON in `NW_CUTAWAY`.

To read a run of your own without the window, from `src-tauri/`:

```bash
NW_VIEW_RUN=<output folder> cargo test --release --lib a_real_run -- --ignored --nocapture
```

With `a_large_mesh_is_recovered` in place of `a_real_run`, and without a folder, it measures a made-up mesh of a million elements.
`NW_KIND=25,8` makes them 20 node hexahedra with 8 points in a bent body.
