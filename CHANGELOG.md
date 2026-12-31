# Changelog

All notable changes to NumerixWeave Studio are listed here. Studio's version is
independent of the NumerixWeave packages; compatibility is decided by the
capability protocol major version only.

## Release checklist

Every release, in this order:

1. Bump `version` in `package.json`, `src-tauri/Cargo.toml` (then
   `cargo update -p numerixweave-studio --manifest-path src-tauri/Cargo.toml`
   so `Cargo.lock` follows) and `src-tauri/tauri.conf.json`.
2. Bump `version` and `date-released` in `CITATION.cff`.
3. If NumerixWeave changed the capability protocol, copy its
   `libs/nw-capabilities/src/nw_capabilities/openapi-v1.json` to
   `protocol/openapi-v1.json` and run `pnpm generate:api`.
4. Add the entry below.
5. `pnpm install --frozen-lockfile`, `pnpm gate:provider-onboarding`,
   `pnpm ci:studio`,
   `cargo test --manifest-path src-tauri/Cargo.toml`.

## 0.2.0 - public beta

### Added

- Studio opens without NumerixWeave and shows the runs in the results folder, for
  example runs that were copied from a cluster. Setting up and running cases
  still needs NumerixWeave.
- Jobs on clusters: choose a cluster program in "Settings", and Studio plans, submits and follows jobs, reads their
  logs, cancels them and fetches their results into the results folder. Every submission needs a click on the plan
  that is shown, and a lost connection never submits twice. Studio sends the open case, when the
  installed NumerixWeave can pack it with its files, or a folder that you have prepared. The plan shows what the job file
  really asks for and which files stay behind, when the program tells. When a job failed before it wrote
  all results, "Take what is there" makes a run of the others that says what is missing. `docs/cluster-runner.md`
  describes the commands of such a program.
- Optional blocks, for example a TiFEM damage or `Law` block, are edited as form
  fields. "Add" creates a block and "Remove" takes it out of the configuration.
- Experimental fields, blocks and values are labelled. The panel "Experimental
  options" lists all of them, shows which ones the configuration uses, opens
  each one, and sets `allow_experimental`.
- "Examples" starts from an example configuration of the selected
  application.
- "How to run" chooses the backend, the number of processes, the launcher and the
  GPUs of a run, as far as the application and the machine offer them. It needs a
  capability service of protocol 1.1 or later.
- With protocol 1.1 a run goes on when its event stream is lost, for example when
  the window is loaded again, and Studio follows it again. It ends with Studio.
- Run results are kept in a folder that you choose in "Settings", by default
  `nw-studio-results` in the home folder. Studio warns, with the size and the date
  of the oldest file, when the folder is larger than a limit that you set (20 GB
  at first). It never deletes results.
- An issue opens its field on the guided page that shows it, or in the complete
  editor when no guided page does.
- With protocol 1.2, a guided page can begin with questions about the case, for
  example how fast a part is loaded. The answers lead to a ready setup, or Studio
  says that there is none. "Use this setup" first lists the values it replaces.
- "Runs" lists the runs in the results folder, those of the open case first. It
  shows how a run ended and what it was run with, opens its results in ParaView,
  its folder, its setup and its output. For this, Studio adds `studio-run.json`,
  `studio-setup.json` and `studio-run.log` to the folder of each run it starts.
- A run that NumerixWeave stopped because it reported too many events is named as such,
  and not only as failed: its results may be complete.
- "Find any setting" searches all fields of the application by name, path and
  description, and opens the one you pick.
- Studio notices when another program, for example an AI assistant or an editor,
  changes the open file. It lists the differences, keeps your unsaved changes until
  you decide, and never saves over a change that you have not seen.
- "Check" says whether a case can run with its files, its mesh and the chosen run
  options, what must be fixed and what needs your decision. The same check comes
  before each run. It needs a capability service of protocol 1.3 or later.
- "Runs" also lists the runs that were started in a terminal from frozen versions
  of the open case.
- "Settings" shows the steps that connect an AI assistant to the case tools of
  NumerixWeave.
- With protocol 1.4, Studio opens cases where they are and finds the mesh beside the
  case. The service reads your home folder and the folders that you add in
  "Settings"; Studio asks when a case needs another one.
- "Save" writes to the open file without a dialog. "Save As…" in the File menu asks
  for a name. Studio asks before a save that would remove comments from a file.
- The check shows where an input file was found when that is not beside the case.
- "Agent" opens a panel in which an agent works on the open case. It reads the case and its input files, and every change that it
  makes through Studio waits for a click. It can be a model on this computer that is loaded in LM Studio, or an agent that you
  have started in a terminal, such as Claude Code. Codex, Copilot CLI, Grok and Antigravity are experimental. The panel shows the
  line that connects each of them, on macOS and Linux.
- "Settings" takes the address of another server for local models that works like the one of OpenAI. This is experimental and not tested.
- "New conversation from here", in an earlier conversation of the "Agent" panel, tells an agent of your choice what
  was said up to that place. The case stays as it is.
- "Show the results" on the page "Runs" draws a run in Studio: one field on the outer surface of a mesh, or in one
  layer of a voxel grid, for each step, with a range of colours that you can set and the value at a place that you
  click or type. The displacement is shown first, else the stress. A mesh can be cut across x, y or z, and elements that have
  eroded can be left out or shown. It needs a run with an index of its results, `view.json`; runs without one open in ParaView as before.
- The results can show stresses and other fields at integration points as values at nodes, "Recovered (SPR)", beside the
  raw means of the elements. This works for hexahedra with 8 or 20 nodes and tetrahedra with 4 or 10, also mixed. Where
  regions meet, each has its own value. Where the points around a node on the outside are too few or lie to one side,
  its value comes from the fits of neighbouring nodes.
- The mean of an element is weighted by the volumes of its integration points also when the run does not give them:
  Studio computes them where it knows the places of the points, up to 50 million of them.
- The results show more numbers of a stress: principal values, Tresca, largest shear, mean stress, pressure, signed von
  Mises, triaxiality, Lode parameter, octahedral shear, J2 and J3. A strain has its equivalent, its principal values,
  the largest shear and the change of volume, when the index of the run names the kind of its shear (`shear`) and its
  `measure`. An element can also show the largest or the smallest number at its integration points, and the value at a
  place names both ends.
- The results of a mesh can be drawn deformed, in true size or times a factor, with a factor that Studio suggests and, if you
  like, the outline of the part before. It holds for every field, cuts, eroded elements, cracks, selections and clicks, for
  saved pictures and for Blender. The text of the picture always names the factor, and says when a step cannot be deformed or
  when units are missing.
- "Analysis" in the results of a run selects nodes or elements: a flat face or a whole surface with one click, an end of the part, a plane, a
  box, a sphere, clicked or typed numbers, a node set, a region, or where a value is above or below a limit. Each choice
  adds or removes, and the picture shows what is selected.
- "Analysis" also draws curves over all steps: the value at a place, or the mean, the least, the greatest and the sum over
  a selection or the whole part, and the share of the volume above a limit. A click on the chart goes to that step. One
  curve can be drawn against another, with the area below it, and beside curves from a csv file. Each result says what
  was assumed and left out, also in the csv file that it can be saved to.
- "Compare with another run" in "Analysis" draws the number on the screen of this run less that of another one, with colours
  around zero, or in percent of the other run. It lists the largest differences with their places. Meshes may differ: the other
  run is then read at the places of this one, and places outside of it are counted. Steps go together by time or by number,
  as you choose, and nothing is computed between them. Over all steps it gives the means of both runs in one chart, and the
  mean and root mean square of the difference. Units are converted; different measures of stress are refused, and so are bodies
  of very different size without named units. Times are converted when you have named the units of both runs. Steps cannot go together by time
  when the units speak for different units of time and you have not. One answer about the units of a run counts for all analyses and for the comparison,
  so each run is asked once, and not at all when it names them. A place on a crack that only the other run has gets no difference and is counted.
- "Error of the mesh" in "Analysis" estimates the error of the stress from the recovered stress, after Zienkiewicz and Zhu: for
  each element, for the whole part in percent, and over the steps. It says which elements hold half of it, and by what the
  mesh should be finer for an error that you want. Without elastic constants it takes a plain norm.
- The colours of a difference and of the error of the mesh show most of the part: they end where 98 % of the drawn values are
  reached, and the caption says what lies beyond. "Full range" shows all.
- Heads of tables keep units and names as they are, no longer in capitals.
- "Show element lines" switches the lines between elements in the picture. At first they are off for a surface of more than 4000 faces,
  where they would cover the colours.
- "Cracks" in "Analysis" finds cracks from eroded elements, or from a field above or below a limit, such as a phase field, a
  damage or a porosity. A crack is connected and long enough; all other damage is counted as spread damage. Each crack has
  its length, area, thickness, mean plane and tips, and the sides that it reaches, and is shown inside of the part. Over all
  steps cracks keep their numbers, with curves of extension along a direction, length, area and speed, and a list of what happens: they start,
  join, split, reach a side or cut the part. The parts that are left are listed with their volume.
- "Forces" in "Analysis" gives the force and the moment on the selected nodes, or through a plane with normal force, shear,
  bending and torsion. "Energies" gives kinetic, stored, internal and plastic energy, the work of forces and the balance, of
  the whole part or of selected elements. Both take all steps or some, and go to the charts, tables and csv files, so a force
  can be drawn against a displacement.
- Forces are checked at nodes without a load. Beside the numbers stands whether they balance, are an estimate, or could not be
  checked, with the reasons. What a run does not name, such as units, constants, or static or dynamic, Studio asks and does not
  guess. What cannot be computed says why before the start.
- "Forces" and "Energies" check the length unit of the mesh with the strain of the run. When they do not fit together, there are
  no numbers, and Studio names the unit that would fit. When you have given the unit and nothing can check it, the table says why.
- "Energies" compares the stress with the law of elasticity on the strain of the run, and names Young's modulus and Poisson's
  ratio that would fit when yours do not. Stored energy that grows by more than the internal work is marked as not balanced.
  With large deformation it is exact for the elastic law of TiFEM, and the table names the strain where another law matters.
- "Energies" and "Forces" show what the solver itself has written for every step: its energies with their total, and the force of supports on a
  node set over the time or against its displacement, with the work below the curve. Studio puts its own numbers beside those of the
  solver and says how far they differ and why. The force of a load is not in the numbers of the solver; "Forces" on the selected nodes has it. Nodal forces, masses and work densities of the solver are used where a run has them.
  A run without them says what to switch on in its case.
- The law of an elastic-plastic material is no question any more when the index of the run settles it. Another yield surface or an
  equation of state is named.
- When only one field of a run can be the displacement or another quantity, a button uses it with one click.
- Results with the same title in "Curves over time" get a number.
- "J and K of a sharp crack" in "Analysis" gives J, KI, KII, KIII and the T-stress along the front of a crack that the mesh
  has, over the steps or along the front in one step. The selected nodes are the front, or a face of the crack that ends there. It says before the
  start what the mesh shows, what is missing, and how much memory and time it takes. Cracks that open in a static, linear
  elastic body in plane strain have been compared with solver runs of known solutions. All others are on trial, and the table says
  in what they differ. It also says about how much of J is missing because of the size of the elements at the front,
  also for a crack with two ends. Elements that are collapsed onto the front or have quarter points are on trial and have no such number.
- With large deformation J of an elastic material takes the work density of the run. Where there is none, the table says up to which strain
  the energy was taken from the stress.
- A configuration with short mappings in braces, as people write them by hand, is read like one with blocks. So the index of
  such a run has its constants, its measure of stress and its node sets. The mesh file is also found where the run was
  started, when the output still lies there, and the reasons say whether `config.yaml` is missing or names no mesh file.
- The question about the units of a run says when the run has multiplied the coordinates of its mesh file, also for a run whose
  index NumerixWeave wrote. When each unit is asked alone, a constant that the run names can be taken with one click.
- Regions from a mesh file have the names of its element sets in "Analysis", as those of an index from NumerixWeave.
- "J of a crack without sharp faces" in "Analysis" estimates J of a crack of eroded elements, of a phase field or of other damage, which
  you pick in the list of "Cracks". It takes J at several distances from the end of the crack, over the steps while the crack grows or against
  the distance in one step, and gives a value only where the distances agree and nothing else speaks against it. Otherwise it
  says why. In a dynamic run the ringing of broken elements is left out and named. It also has K derived from J, the Gc of the case where the run names it, and the extension of the crack for "Toughness JIc". It is an estimate for
  the kinds of cracks that were compared with solver runs of known energy release, and on trial for all others.
- A material can be "linear elastic with damage", in `view.json` and as an answer.
- Where a run names the density of its materials and no field of it, the parts that cracks leave have their mass and velocity too.
- "Follow them over all steps" says when the speed of a crack is above that of shear waves, where a dynamic run names its constants.
- The internal work of a run with eroded elements is compared with that of the solver only until the first element erodes. The solver takes the
  work in these elements out of its sum, and Studio keeps it.
- "Toughness JIc" in "Analysis" gives JQ, JIc and KJIc after ASTM E1820-21, from J and the extension of a crack, or from force
  and displacement with the crack size of each step, also from csv files. It lists each rule and whether it holds, and draws the
  construction with its lines. The result is an estimate from a simulation and not a test result.
- `view.json` can name the materials, the formulation of the elements, static or dynamic, and more quantities.
- A run without an index of its results, such as one of an older NumerixWeave or one that was copied from a cluster, can get
  one from Studio when its files are the raw ones of TiFEM, TiFFT or TiPF. "Runs" says what will be shown and what is
  missing or not certain, and "Make these results readable" adds the index. No other file is changed. For TiFEM the index also
  names displacement, velocity, acceleration and plastic strain, and from `config.yaml` static or dynamic, the formulation of the
  elements and the constants of plain elastic and von Mises materials, where these are certain.
- A run of a NumerixWeave that writes `view.json` itself needs fewer answers in "Analysis": regions with their names and
  constants, static or dynamic, the kind of the elements, and sets of elements and faces come from there. When a run names
  no unit, one answer such as "m, kg, s" counts for all of them. An answer that the run contradicts is marked in the table.
- The picture and the work on it stay when a running program adds steps to its index.
- When the files of such a run say more later, for example after more steps, "Update the list" makes the index again. Studio
  replaces only an index that it wrote itself and that nobody has changed.
- "Choose the mesh file…" adds the regions and node sets of a run whose Abaqus input file lies elsewhere. The file is only
  read, and only used when its nodes and elements are those of the run.
- "Add runs from a folder…" on the page "Runs" lists runs that lie elsewhere, for example fetched from a cluster, without
  copying them. Studio never writes into such a folder. The page shows these folders, also when one is not available, and
  takes them off the list.
- "Save picture" in the results of a run writes what is drawn as a PNG, with the scale of colours and a caption, as large
  as in the window or twice as large. "Save all steps" writes numbered pictures of all steps that have the field into a
  folder, with one range of colours for all of them. It never replaces a file there.
- Wedges with 6 nodes have recovered values, weighted means, forces, energies and J, when the run names the order of their six
  integration points or the user does.
- "Render with Blender" in the results of a run lets your own Blender draw what you see on a mesh: this step, all steps
  as pictures, or a film. It needs Blender and the public project NW Blender with its `render_preset.py`. With a newer one, light and
  lines between elements show the shape of the part.
- "Cutaway of two limits" in "Render with Blender" draws the elements beyond two limits, for example of shear damage and of
  porosity, as two translucent layers, with a white outline around those beyond both. The cut of the window opens them, and
  gray lines show the edges of the part. Each picture names its step, both numbers, limits and units. It needs an NW Blender that
  has a cut for layers.
- An example from an installed NumerixWeave package finds its mesh or voxel file without a
  checkout.

### Changed

- Guided pages are much shorter. Required and essential fields and the values you
  set stay in view; the other fields are under "More options", which opens by
  itself when one of its fields has an error. Each field appears once.
- The steps that are not open are shown as one line each. So are the items of a
  list with several items, such as boundary conditions.
- A step is marked "Valid" or with the number of errors only after the current
  configuration has been checked. Earlier steps no longer get a tick by themselves.
- "Open YAML" is now "Open" and shows the guided pages instead of the complete
  editor.
- The window has one header. "Locate venv" and "Reload sidecar" are now in
  "Settings", under "Python environment".

### Fixed

- Forces and energies of a run that starts from rest were marked "could not be checked" because of its first step, in which
  hardly any node has a force. The other steps count now, and a note names the first one.
- J and K of a round crack in plane strain no longer say that plane stress would fit better.
- On the first start, Studio starts the simulation service as soon as you have
  chosen the NumerixWeave folder. Before, it waited without end until you started
  it again, and a cancelled folder dialog left no way to go on.
- A configuration started from nothing has the version of its format. TiPF
  refused it before.
- Guided pages: fields without a special widget keep their type, so a number is
  written as a number and not as text. Errors appear at the field they name, and
  labels no longer switch a field of the same name in another block.
- Blocks with several types (for example TiFEM `Elastic` and `Plastic`) are edited
  as fields with a type selector; before, typing replaced the block with text.
- Clearing one number of a list no longer moves the others, a removed block or
  row stays removed, and a number such as `1e-3` can be typed without a pause
  losing it.

- Complete editor: a field that accepts values of different types (for example
  a number or a list, as in TiFFT `grid.spacing` and TiFEM load values) shows
  the type of the current value. Choosing a type no longer replaces the value
  with an empty object.

- A configuration created in Studio can be validated, saved and run; it lacked
  the schema identity that the service requires.
- Numbers are stored as typed. A page drawn again while the user typed could turn
  `0.025` into `25`. Integer fields read `1e3` as 1000 instead of 1.
- Cards show each property once. A field that is emptied keeps its control, and
  emptied or renamed entries no longer change the entries next to them.
- Questions before unsaved changes are lost, and before actions that ask for
  confirmation, appear in the desktop app as well.
- After a restart of the service, Studio stays on the application of the open
  document. A slow answer for one application no longer changes another one.
- "Run" on the Output/Run page starts one run, not two. A refused start shows the
  reason. "Show in folder" shows the results of a completed run.
- Choosing a type of value writes the name that belongs to it, and no longer keeps the name of the type before.
- "Validate" checks the configuration again instead of failing, and the search in
  the complete editor finds single sections.

### Documentation

- Known limitations: values without a fixed type are entered as JSON, and choosing
  the backend and several processes needs protocol 1.1.

### Security

- Studio writes only to files that the user has chosen in a dialog, and replaces a
  file in one step.
- The token of the local service is no longer on a command line, where other
  programs could read it.
- The window has a content security policy.

## 0.1.0 - public beta

First public release.

### Added

- Tauri 2 desktop shell (Rust) that verifies a selected NumerixWeave workspace
  Python, launches the installed capability service with
  `python -m nw_capabilities serve` on an ephemeral loopback port with a
  per-launch token, waits for its ready handshake, and stops it on exit.
- TypeScript client generated from the pinned capability protocol
  (`protocol/openapi-v1.json`, OpenAPI 3) with `openapi-typescript`;
  `pnpm check:api` fails when the committed client drifts from the protocol.
- Provider discovery from the service: the TiFEM, TiFFT and TiPF providers of
  NumerixWeave appear with their templates and schemas; a provider that fails
  to import is reported on its own while the others stay usable.
- Configuration authoring: provider-guided workflow pages with built-in
  widgets, the complete schema editor as the fallback, provider evaluation
  diagnostics, and a canonical YAML preview. Documents open from and save to
  user-chosen YAML files.
- Runs: start and cancel a run of the saved document, with stdout, stderr,
  exit status and provider-reported artifacts in the run record.
- Absolute file-system paths are redacted from telemetry and snapshots.
- Protocol-major compatibility check that stops before any document change
  and names the expected and observed versions.
- `pnpm check:protocol-sync` and `pnpm ci:research` to byte-compare the
  protocol copy with an explicit NumerixWeave OpenAPI file.
- `scripts/build_all.sh` to build unsigned bundles for the host platform.

### Known limitations

See `docs/known-limitations.md`: local, trusted, first-party use only; no
signed installers or automatic updates; YAML comments are not preserved;
tested on macOS (Apple silicon) and Linux (arm64 bundle, x86_64 test suites);
**not tested on Windows**.
