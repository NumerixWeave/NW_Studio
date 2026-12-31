# Known limitations

Studio is research software for trusted, local, first-party NumerixWeave
environments.

- Remote capability servers and multi-user deployment are unsupported.
- Arbitrary or malicious third-party providers are not sandboxed.
- The local service uses an inexpensive loopback token; it is not a remote
  authentication system.
- Source installation is the supported distribution model. Signed installers,
  automatic updates, release channels, and hosted telemetry are out of scope.
- YAML is rendered canonically; comments and original formatting are not
  preserved.
- Tested platform for 0.2.0: macOS on Apple silicon (arm64). The test suites also
  run on Linux x86_64 in CI, where no bundle is built. The app itself was last
  tried on Linux with 0.1.0 (arm64, Ubuntu 24.04; AppImage bundle).
- **Windows is not tested.** No Windows build, bundle or test run has been
  made for this release; the `msi` bundle target is configured but unverified.
- macOS is the primary development platform.
- Compatibility is protocol-major only. Historical compatibility modes and an
  old-GUI rollback path are intentionally absent.
- Values without a fixed type, for example the parameters of a TiFEM `Law` card,
  are entered as JSON: a number as `1.5`, a text as `"name"`.
- Backend, number of processes and GPUs are chosen in Studio only with a
  capability service of protocol 1.1 or later. An older service starts each run
  as one process on the backend named by `TI_BACKEND`, `cpu` by default. Runs on
  several GPUs then start from a terminal; `python -m tifem.parallel --help`
  shows the commands.
- The questions on the guided pages need a capability service of protocol 1.2 or
  later. With an older service the pages show their fields only.
- A document from an example reads its input files from the example's folder, also
  after it is saved elsewhere. When the saved file is opened again, that folder is
  not known any more: give the paths of the input files relative to the
  NumerixWeave checkout.
- Studio never deletes run results, so the results folder grows. "Settings" shows
  its size and the date of the oldest file, and sets the size from which Studio
  warns. Each run has a folder of its own, named by the run's identifier. The page
  "Runs" lists them.
- "Check" needs a capability service of protocol 1.3 or later. With an older
  service, Studio validates the configuration only, without its files and mesh.
- With a capability service of protocol 1.4 or later, a relative path of a mesh or
  another input file starts at the case file, and then at the NumerixWeave checkout.
  An older service looks in the checkout only and refuses full paths.
- The "Agent" panel and the "AI assistant" settings need a NumerixWeave that has the
  command `numerixweave-capabilities mcp`. Without it, Studio says that the version
  is too old.
- An agent in your terminal has its own tools for files and commands. It can change
  the case, read other files or start a run without asking in Studio. The clicks in
  the panel hold only for what it does through Studio. When the case changes in
  another way while the agent works, Studio stops and says so, but it cannot prevent
  it or say who it was.
- Connecting an agent from a terminal works on macOS and Linux, not on Windows. When
  two Studios are open, the first one has the connection.
- Studio does not see what you ask in the terminal, and it shows an answer only when
  the agent gives it to Studio.
- The limits for an agent in a terminal, 60 calls and three refusals, go on over several
  questions until you send a message, allow a change or press "Allow requests from the
  terminal". After many questions in the terminal alone, Studio stops once and asks for that.
- Any program of your own user account can connect while the panel waits for one. The
  name in the panel is what the program calls itself.
- Codex, Copilot CLI, Grok and Antigravity are experimental, from a terminal and
  where Studio starts them. Some programs give up on a long wait. The agent then has
  to ask again, and may need to be told so. From a terminal, Claude Code, Codex, Copilot
  CLI and Antigravity were tried on macOS with one small case. Grok was not tried.
- When a program disconnects and another one connects in the moment in which Studio saves
  the case for a message, the message can go to the other one. When a program has given up
  on a wait, a message can get lost if it does something else at that moment. Send it again.
- Local models from another server than LM Studio are experimental and were not
  tested. Studio does not know how much room such a model has. It cannot use
  addresses with `https`, or servers that need a key.
- When the command `mcp` has no option `--start-in`, the agent is told only about input
  files beside the case. It may call a file missing that Studio finds. The panel
  says so.
- The service reads files in your home folder and in the folders that you add in
  "Settings". When a file is elsewhere, Studio asks whether to add its folder.
- Studio looks at the open file every few seconds. It compares values, so a
  comment that another program adds is not shown. Studio asks before a save that
  would remove comments.
- Runs of a frozen case are listed only while the case that was frozen is open.
  Studio does not start frozen cases; that needs a terminal.
- "AI assistant" in "Settings" shows where the list of readable folders is. When
  your terminal sets `XDG_CONFIG_HOME` and Studio was not started from it, the case
  tools look for the list there instead.
- Sending the open case to a cluster needs a NumerixWeave with the command `numerixweave-capabilities bundle`. The
  public beta 2026.12.2 does not have it. A folder that you have prepared can be sent with any version.
- "Render with Blender" needs NW Blender 0.5.0 or later, which has the file `render_preset.py`. It was tried with Blender 5.3 on macOS only.
- "Show the results" needs an index of the results, `view.json`. Later versions of NumerixWeave write it
  with each run. For the others Studio can make one, see below. Meshes of tetrahedra, hexahedra and wedges, and voxel grids, are shown.
  Elements with curved edges are drawn with straight ones. Of a mesh the outer surface is drawn, up to
  2 million triangles. A cut follows the elements: it hides those with their middle beyond the plane.
- An index from NumerixWeave names no units. "Units of the run" in "Analysis" takes them for everything at once, and Studio cannot
  check that answer. It does not count for pictures, except for those of a comparison and of the error of the mesh. An index of an earlier version does not say whether an elastic-plastic material
  has an equation of state or another yield surface, so its law is asked. With another yield surface there is no stored energy and no
  plastic work of Studio. The length of a phase field is only compared with the size of the elements. Its Gc stands beside "J of a
  crack without sharp faces" as the value of the case: Studio does not compute or check it.
- While a run goes on, the results show the steps that were there when you opened them. Show them again for the later ones.
- A face set is shown by its nodes. A set whose faces are of two kinds is not in the index.
- The deformed shape is for meshes, not for voxel grids. It needs a field with x, y and z at the nodes. When the run does not
  name one as the displacement, you say which it is, and Studio cannot check that. Fields that the run names as
  something else are not offered. The colours, a cut and the numbers of
  "Analysis" do not depend on it: a cut follows the places before the displacement and hides whole elements.
- The deformed shape is in true size only when the units of the mesh and of the displacement are both known, or the same. The
  index that Studio makes has no units, so Studio says there that the size may be wrong. An answer about units in "Analysis"
  does not count for the picture.
- The suggested factor belongs to the step on the screen. All steps are drawn with the factor that is set, so a later step with
  larger displacements can look exaggerated. Nodes of eroded elements can fly far away when these elements are shown.
- The outline of the part before the displacement has the edges where faces meet at more than 30 degrees. A round part has few
  or none. Blender does not draw it.
- Of a folder that you add, Studio looks at the 2000 newest folders in it, and says how many others there are.
- "Make these results readable" knows the raw files of TiFEM, TiFFT and TiPF. Runs that kept only `.vtu`, `.vti` or NumPy files,
  runs in several pieces, meshes with several types of elements and compressed fields stay with ParaView.
- The index that Studio makes has no units, also not for the constants of a material. It names materials only when `config.yaml`
  describes them in a plain way: isotropic and elastic, alone or with one of the usual hardening laws, and without damage, an
  equation of state or an orientation. Everything else Studio asks.
- The same index names which stress and which strain a field is only when `config.yaml` is
  there and no version of the solver did something else with that setting. A TiFEM run at finite strain from before
  December 2026 has these names only when its configuration has the key `tl_tangent`. For a TiFEM run from before December 2026,
  Studio also compares the strain of the last step with the displacements, because the first versions added up stresses and
  strains over the steps, or stored no strain. Without a strain that fits, or a key of a later version in the configuration, stress and strain
  have no principal or equivalent values. A strain of TiFFT is shown by its
  components only: most of its solvers store the gradient of the displacement there. Versions of TiFFT from before August 2026 could store zeros as the stress in
  some materials. Studio leaves the stress out only when all of it is zero. With a wrong or changed `config.yaml` in the
  folder, the names are wrong too.
- Regions and node sets come only from a flat Abaqus input file, up to 64 MB, whose nodes and elements are those of the
  run: in the folder of the run, or chosen by you. Studio cannot see whether the sets in the file were changed after the run.
  To take them from another file after the index was made, remove the index first. Names of materials are not shown.
- Studio updates only an index that it wrote and that nobody has changed. It does not update a `view.json` that was copied
  together with its run into an added folder, because it writes nothing there.
- Older versions of TiFFT and TiPF did not clear their output folder. Steps that the `.pvd` file of the run does not name are
  left out. Without that file, Studio can only say which steps look older than the ones before them.
- "Recovered (SPR)" in the results is there for hexahedra with 8 nodes (1 or 8 integration points) or 20 nodes (8 or
  27), for tetrahedra with 4 nodes (1) or 10 nodes (4), and for wedges with 6 nodes (6) when the run names the order of
  their points, in an order that Studio knows.
  A run whose points are in another order must name it in `view.json`: Studio cannot see it from the numbers.
- Recovered values are less exact on the outside of a part than inside, most of all with 4 node tetrahedra: in a part
  with only one or two layers of these they can be further from the truth than means of the points. Where the points
  around a node are too few or lie to one side, the value comes from the fits of neighbouring nodes, else from its own
  points. Studio says at how many nodes the value comes from neighbours, from a linear fit in place of a quadratic one,
  or is a mean.
- A surface with more than 5 million elements around it has no recovered values, nor has one with more than 2 million
  where some elements have nodes between their corners.
- Where the run names no regions, a jump between two materials is smoothed in the recovered values. A recovered value is
  an estimate. It can be higher or lower than every value at the integration points.
- The invariants of a strain need the keys `quantity`, `shear` and, for the change of volume, `measure` in `view.json`.
  Studio does not guess them. The change of volume of a Green-Lagrange strain needs a strain without a unit, not one in
  percent. Studio does not make a Cauchy stress of the first Piola-Kirchhoff stress and the deformation gradient.
- "Analysis" sees the saved steps only, and says how far apart they are. Its places and volumes are those before any
  displacement. The mean over elements is weighted by their volume. The value of an element is the same as in the picture. The mean over nodes is a plain mean,
  without nodes that belong to no element when it is that of the whole part. Curves of a selection use raw values; a
  recovered value is there for one node at a time, and each step then reads the elements of the mesh again.
- "A flat face" in "Analysis" ends where the surface bends by the angle against the clicked face. "A surface up to its
  edges" compares neighbours, so it follows a finely divided round surface all the way. Both begin on the outside of the
  part, not on a face that a cut has laid open.
- "Compare with another run" compares saved steps. When their times differ, Studio says by how much and changes nothing. A run names no unit
  of time, so times in seconds and milliseconds are not told apart.
- With different meshes, the values of the other run come from its recovered values. Near a crack tip or another singular point these are smoother than
  the stress of the elements, so raw values differ from them even when both runs have the same stress: by 3 % in the root mean square, and most
  at the tip, in a plate with an edge crack. Show "Recovered (SPR)" to compare recovered values on both sides. Where nothing can be recovered, as with
  wedges, the value of a whole element is taken, and small differences mean nothing.
- A place that lies outside of the other body by more than 1 % of an element there has no difference. On a round surface with
  coarse elements these can be many. Studio counts them. A node on a face of a crack gets the value of the same side only
  when the other mesh has the crack at the same place. Where only the other run has a crack, places on it have no difference, and
  places beside it have a large one. Studio finds it by nodes that lie on each other, so a crack made of eroded elements or of a
  phase field is not one here.
- Studio asks for the units of each run that names none, once for all analyses, and keeps the answer until its window is closed. When you leave
  the question open for both runs, it takes their lengths as equal. It then refuses bodies whose sizes differ by more than a factor of 9 and
  states smaller differences, so inches against centimetres are only stated.
- A curve of the other run at "the selection" is of the nodes or elements that are selected in the shown run, also when the other
  run has a set of the same name with others.
- Voxel grids are compared only with the same grid, and never with a mesh. The largest or smallest number at the points of an element is
  compared only on the same mesh. The signed equivalent stress and eroded elements are not compared.
- A relative difference has no number where the other run has less than 1 % of its largest value in the step. The means of a field at nodes give each
  node an equal part of the volume of its elements, which is not exact on uneven meshes.
- Comparing two meshes of a million elements needs about 2 GB of memory, and as much again while the curves over all steps are computed. Meshes with more than 5 million elements, or 2 million where some have nodes between
  their corners, have no recovered values in the whole part, so the other run gives values of elements then.
- Blender does not draw differences or the error of the mesh.
- "Error of the mesh" is an estimate from the recovered stress, not a bound. It is good where the stress is smooth. At a crack tip, a sharp corner
  or a point load the error stays large with any mesh, and the wish for finer elements never ends there. Where the run names no regions, the jump
  of the stress between two materials counts as an error. It does not see the error of the model, of the time steps or of
  plastic strains. The energy norm needs linear isotropic elasticity; the plain norm has no meaning as an energy.
- For elements with 20 nodes and 8 integration points the estimate is about a fifth to a quarter too large, also at a crack tip, and more on
  coarse meshes. Between the 8 points a run does not have the stress of the element, so Studio warns and does not correct it. For hexahedra with one
  integration point it is the error of a stress that is constant in each element.
- Wedges are compared, and have an error of the mesh, with six integration points whose order the run names. Without the order, or with another
  number of points, they have no recovered values: then there is no error of the mesh, and Studio says why.
- A value that equals a limit in seven digits is neither above nor below it.
- Curves from a csv file are drawn as they are. They have no steps, so they cannot be drawn against a curve of the run.
  Studio does not convert units: a column of times with a unit gets a chart of its own. A file whose commas could stand
  before decimals or between thousands is refused.
- The colour of a selection and the cracks in the picture are not in saved pictures, nor in those of Blender.
- "Cracks" takes connected damaged elements, so all sizes depend on the mesh and on the limit. A second limit shows how
  much. A length can be wrong by about one element at each end. An area is an estimate: in tests up to 8 % too large with
  hexahedra or voxels, and up to 15 % with tetrahedra. Branches that lie close can make it up to 10 % too small. Coarse or
  thick damage can be worse.
- In a thick part the length of a crack also goes across the thickness. For growth through the part, say where the crack
  grows to (along x, y or z only), or give the width of the front, which gives a mean extension from the area. Without a
  direction, growth along the front and in thickness counts as extension too. That is not fit for a resistance curve.
- The extension counts from the first step in which the crack was long enough, not from the notch. With a direction it is
  that of the farthest place of the front, not of its mean. When another crack joins, the extension along a direction and
  the mean extension can jump; without a direction there is none from then on. The list of events names these steps.
- A crack that closes on itself, such as a ring around a bar, has no length and no tips. Use its area.
- Elements that touch over an edge are not connected at first. A thin inclined crack can so be counted as many short ones.
  Studio says when groups touch in this way, and "an edge or a face" joins them.
- Notches and holes get their names from the shape of the outside. A groove around a round bar counts as a side of the part.
  A grid of voxels ends at its borders, also when the run was periodic, and its cells cannot be eroded.
- One connected group may have up to 3 million elements. For more, Studio asks for another limit.
- Parts that are left have a mass only when the run names a field with the quantity `density`, and a velocity only with one
  of the quantity `velocity` too. They are not followed from step to step.
- "Forces" and "Energies" in "Analysis" need a mesh and the stress at the integration points. What the index does not name,
  Studio asks. Voxel grids are not covered. Wedges need the order of their integration points, which no solver has by
  itself: it comes with an installed element. Other points than three in the triangle on two heights are not known.
  With points of another kind, which the index of the run or its `manifest.json` tells, there are no forces, whatever order is named. The check
  that nodes without a load keep no force hardly ever tells the two orders of a wedge apart: five stress fields in
  equilibrium all balanced with the wrong name, with moments that were off by about 1 %. Recovered values have no such check.
  With the wrong name the field x, on three cubes across a block of size 1, was off by up to 0.33. So take the name from the
  element table, not from the check. Masses of wedges that follow from a density assume these six points too. Answers are
  kept while the window is open, not longer, and count for the run as it was when they were given: a run that wrote more steps is asked again.
- Energies and reactions of the solver are there only when the case has asked for them, and "Forces" and "Energies" say so. Their
  units come from the one answer for the whole run; units that are named one by one count when those of length and stress are known and go together as programs use them. The work below a force
  against a displacement holds when all nodes of the set move alike.
- The force of the solver on a node set is that of supports only. Loads on these nodes are not in it, so a set that is only loaded shows
  about zero, and Studio says so. For the force of a load take the force on the selected nodes, which has the saved steps only.
- The energies of the solver are those of the whole part, and hold more than the stress shows, for example hourglass control and
  cohesive forces. A solver writes no stored elastic energy; Studio compares its own with the internal less the plastic work,
  which is not quite the same.
- A click on a curve of the solver goes to the saved step that is nearest.
- The window takes one selection at a time: the work of forces on nodes goes with the energies of the whole part, not with
  those of selected elements.
- Studio cannot see whether a run names its stress rightly. When the forces do not balance with a Cauchy stress but do with a
  small strain one, it says so and lets the user choose. The numbers of a wrong name can differ by less than 1 %.
- Forces and work follow from the stress. Elements with hourglass control or of the F-bar kind are refused, because their
  forces are not in it. Contact, cohesive and damping forces are missing. A dynamic run needs accelerations for a force on
  nodes.
- The check of forces looks at nodes that should have no load. It says little where the stress is nearly uniform. It marks a
  right result as not balanced under gravity and other body forces, and on a very coarse mesh, where supports and loads are at
  a quarter of the nodes.
- The check cannot always tell the order of the integration points, for example in pure bending. Studio then names the other
  order and how much the numbers differ. Until a step rules the other order out, each step is read twice.
- Without units the numbers are in those of the run. When some are named and others are not, a number without a unit can be
  wrong by a factor such as 1000; Studio says so beside it. Only stored energy is refused then.
- Studio can check the length unit only when the run has a strain at the integration points and a displacement with a unit that
  is not from you. It sees factors of ten, not inches, and not a unit of the stress that is wrong for the force. Some old runs have
  added up the strain over the steps. Studio sees that only when other steps are saved too, and with a single one it can take the
  sum for a wrong unit.
- The hint about Young's modulus and Poisson's ratio needs the strain too, and for materials that yield the plastic strain. It
  misses errors that change the stress by less than 5 %. Thermal strain and damage give no hint, but can also make stored energy
  larger than the work. So can stress from before the first step. When that is distributed as the strain, Studio cannot tell it
  from another Young's modulus.
- Where a body turns a lot between two saved steps, the internal work is wrong, and what is not recoverable with it. Studio says so
  only when stored energy grows by more than the work. Stored energy does not depend on the way.
- Weight and other loads that act on the chosen nodes themselves are part of their force, so the force of a support is that
  sum less these loads.
- Stored energy is given for linear isotropic elasticity only: not with damage, an equation of state, or constants that vary.
  With large deformation that of a material named as elastic is the energy of a law after St. Venant and Kirchhoff, as TiFEM has it. For
  one that can flow it holds for small elastic strains. Above 0.1 % of strain Studio names the strain, and that another law can change the
  energy by about three times this, unless the work density of an elastic run is there to compare with. Plastic work is given for von Mises materials with isotropic hardening only. Studio knows of
  kinematic hardening only where the index or the user names it.
- Work is summed over the saved steps, so it is an estimate. What happens between two steps is not seen. Energy that is not
  recoverable is not all dissipated.
- An element that is named as eroded counts as gone. A run whose eroded elements still carry pressure or mass gets too small
  forces and energies. The work in an element between its last step and the next is not counted.
- Forces and work keep all nodes in memory, up to about 400 bytes for each: 12 GB for 30 million nodes, by calculation. The
  faces of the mesh come on top while the outside is searched.
- "Save picture" can fail for a picture twice as large when the graphics of the computer do not allow the size. Studio
  says so and writes nothing. Lines between elements stay one pixel wide, so they look thinner in a larger picture.
- "Render with Blender" is for meshes, not for voxel grids. It needs an NW Blender that has `render_preset.py`. It has been
  tried with Blender 5.3 on macOS only. Without the choices "Light" and "Element lines", which need an NW Blender that has
  them, faces of one colour run into each other. Light makes turned faces darker: compare their hue with the scale, not
  their brightness, and do not use it with "black to white". Recovered values are blended as colours within a triangle,
  which can differ a little from the window. The text lies over the lower left of the picture and can cover a part that
  reaches there, unless the scale is put below the part.
- "Cutaway of two limits" needs an NW Blender that knows a cut at a coordinate. It draws the elements beyond the limits, and of
  the part around them only the edges, where faces met at more than 30 degrees before the displacement. A round part has few or
  none, and with more than 200,000 of them in all steps together there are none. An element counts with its raw mean, and one
  without a number is not drawn, but counted beside its limit. A part cannot be drawn deformed when one of the steps lacks the displacement. All steps
  together may have 2 million triangles. The words are small in a picture that is higher than wide.
- When Studio itself is killed, or closed while the drive with the results does not answer, the temporary folder
  `nw-studio-blender-…` of a drawing can stay behind.
- "J and K of a sharp crack" has been compared with 19 solver runs of cracks with known solutions: a plate with a crack in its
  middle or at its edge, a compact specimen and a round crack. All were static, linear elastic, with small strain, in plane
  strain, and opened without shear (mode I), with hexahedra of 8 or 20 nodes and 8 points, and tetrahedra of 10 nodes and 4 points. For
  such cracks the table is "computed", or an "estimate" when Studio sees a doubt. Every other one stays on trial: shear, plastic flow,
  large strain, a dynamic run, plane stress, other elements, or the work of the stress from the run. Do not decide from those
  numbers alone.
- In these runs, with 10 elements along the crack, J was 3.6 to 7.4 % too low with 8 node hexahedra, and 1.1 to 3.5 % with 20 node
  hexahedra and 10 node tetrahedra; with 20 elements, 2.0 to 4.0 % and 0.5 to 1.8 %. K from J is low by half of that. KI of
  the table can be nearer or farther: 0 to 6.0 % and 0 to 3.2 %. KI from the opening of the crack was up to 5 % off, so it is only
  a second look. The T-stress was within 3 % in the plates and the compact specimen. On the round crack, where the elements around
  the front are skew, it was off by 2 to 5 % in the mean and did not get better with smaller elements.
- The error of J that Studio names from the size of the elements at the front is an estimate. Its two constants were fitted to these
  same runs, so that the true error was between 0.55 and 1.55 times it there is no proof. It was then compared with 15 plates that had no
  part in the fit, solved by another program: edge cracks over 0.1 to 0.8 of the width, 2 to 64 elements of 8 nodes
  along the crack. The true error was 0.8 to 1.2 times the estimate. The constant for 20 node hexahedra and 10 node tetrahedra has
  no such check. A crack between two fronts counts with half of its length. There is no estimate for other elements, a front that does not lie
  in one plane, a front that is chosen only in part, or a dynamic run.
- Elements that are collapsed onto the front, or have their middle nodes at a quarter of the edge, were in none of these runs. J with them
  stays on trial and has no estimate of the error of the mesh.
- With large deformation J of an elastic material takes the work density of the run. Without one it takes the energy of a law
  after St. Venant and Kirchhoff, as TiFEM has it, and names the strain. With another elastic law the energy can be wrong by about three
  times this strain. With damage it is always taken from the stress.
- A run names no unit of its times. When you compare runs by time, Studio converts them only when you have named the units of both runs as one
  of the systems. It refuses to match by time when their units speak for different units of time, and says so when it cannot know.
- J and the stress intensity factors need a sharp crack that the mesh has, with two faces
  that lie on each other, or half of a body with the crack in its plane of symmetry. A notch, a crack of erased
  elements and a phase field are refused; "J of a crack without sharp faces" is for these. J is twice the half in a half model, and there is only KI.
- J does not contain loads on the crack faces, contact, body forces, thermal or initial strain or damage, and expects one
  material in the rings. Studio marks the result as an estimate when it sees a sign of these. With plastic flow it needs
  the work of the stress at the integration points, and J holds only while the load grows in proportion. A run
  that moves needs the acceleration and the density.
- Rings that agree do not show that J is right: the mesh has its own error, the same in all rings. In a long plate
  with an edge crack over half its width, 8 node hexahedra gave J 18, 10, 5 and 3 % too low and KI 11, 6, 3 and 2 % too low, with 5,
  10, 20 and 40 elements along the crack. 20 node hexahedra had J 7, 4 and 2 % too low with 5, 10 and 20. Studio marks a result
  when the size of the elements lets it expect an error of J above 2 %, and when J and J from K differ by more than 1 %. The
  second is a sign and no measure: in one run they differed by 0.4 % and J was 6.4 % too low. With plastic flow or large strain there is
  neither. Always compare with a finer mesh.
- JIc from a simulated resistance curve is an estimate and not a test result after ASTM E1820. The rules follow
  E1820-21; later editions were not compared. The standard also asks for a second specimen that is broken
  open, and has rules on fatigue cracking, alignment, rate and temperature, which Studio cannot check. It has another
  way to JQ for specimens that break early, which Studio does not have.
- The length of erased elements or of a phase field does not contain the blunting of the tip. Studio adds it when
  it is told so; otherwise JIc comes out too high, by 25 % in one example.
- A step in which elements in the rings around the front are eroded has no J there. For a crack that grows by erosion take "J of a crack
  without sharp faces", or force and displacement with the crack size of each step. In a dynamic run J needs the accelerations and the density.
- "J of a crack without sharp faces" is an estimate for the kinds of cracks that were compared with solver runs of known energy release, and on
  trial for all others. It is never better than an estimate. J is the energy that flows into the damaged zone, which is the energy release of the crack only
  in an elastic body and when the zone moves on without a change. Studio cannot see whether it does.

  | Compared with 12 solver runs | J off by |
  | --- | --- |
  | eroded crack, one element wide, centre crack in a plate, 4 runs | -0.07 to +0.03 % |
  | the same in a compact tension specimen, 4 runs | -1.03 to -0.75 % |
  | phase field AT2 in a compact tension specimen, `l` of 3 and 6 elements | -1.7 to -0.2 % |
  | phase field AT1 in a compact tension specimen, `l` of 3 elements | -0.8 to -0.4 % |
  | phase field AT2 in a bend bar, `l` of 3 elements | +1.3 to +2.0 % |

  All were static, linear elastic, with small strain, in plane strain, opened without shear, with hexahedra of 8 nodes and 8 points. In the eight runs
  with an eroded crack no solver eroded elements: the crack was a region with almost no stiffness, and a script added the marks "eroded".
- These stay on trial, and the table names those that apply: plane stress, a dynamic run, plastic flow or a law that is not linear elastic, large strain, the work
  density of the run in place of half of the stress times the strain, no elastic constants, other elements anywhere in the mesh, a half model, a crack with
  a clear part of shear, an eroded crack more than one element wide, erosion together with other damage, damage of another kind than erosion
  or a phase field AT1 or AT2 that the case names, a phase field with fewer than 3 elements over its length `l` near the end of the crack, not counted along its front, or without a
  length in the index, and other damage near the end. Do not decide from those numbers alone.
- When a crack grows into a region of another material, or of one that is not known to be the same, there is no J from there on. An end that lies between two such regions has none either. An eroded crack has one when it is chosen in such a step. The Gc beside J is always that
  of the place where the crack was chosen.
- It needs a crack through the whole thickness, straight near its end, with a growth that you give, and room: 8 elements
  or more between the end of the crack and each side of the part, a hole, another crack or another region, and 12 to the other end. So a crack
  from an edge needs 8 elements along it and 8 across the ligament. A compact tension specimen with holes needs 10 from the load line to the end
  of the crack at half of the width, and 14 at 0.7 of it. A row that is eroded along a slit in the mesh, up to its end, counts as the same crack when at
  least 4 elements are eroded. When a node still holds the two faces together, there is no J. With a phase field the room begins about
  4 to 6 lengths `l` from the end. So the first steps of a crack, and the last ones before it cuts the part, have no J.
- A crack of eroded elements is a slot, and J is above that of a sharp crack: in an edge crack by 1 to 4 % with 32 to 8 elements along it and
  one across it, and by almost 30 % with 10 along it, three across it and half of the width cracked. The distances agree all the same. The table says beside
  the numbers how much it can be, but J is not corrected. Compare with a finer mesh.
- A growth that is a few degrees off gives a wrong J that is the same at all distances when the crack slides as well as opens. Studio compares the
  growth with the elements of the crack, which show it to about 2 degrees only.
- A band of damage behind the end can still carry load. J has this part, and there is no J when it is more than 10 %. How much it is depends
  on the stiffness that is left and on the size of the part. Where the band starts within the distances, J is off by a few percent there.
  Where J needs the work density of the run, damaged elements are left out, and the limit is 2 %.
- In a dynamic run J leaves out the inertia and the kinetic energy of damaged elements, because the nodes of broken ones ring. The table says how much this
  is from 2 % of J on. Where these elements hold more than a quarter of the mass, there is no J. With a tenth to a quarter
  J can be up to 5 % too high when the crack runs steadily, up to half of the speed of shear waves. No such limit is known for a body that swings around a crack at rest.
- A branch is seen farther from the end than 3 elements and 1.5 mean widths of the crack, when its arms leave the width that the crack has behind its end or have a gap
  between them. A band that only becomes wider, over more than about 1.5 times its width, counts as one crack.
- The tip that is found with a limit of a phase field lies behind the one that the load sees, by about 1.5 lengths `l` in that run. The extension is
  not wrong by this while the crack grows steadily. But it counts from the first step in which the crack is long enough: a jump before it, or a crack that is
  still shorter than the shortest one you ask for, is missing in a resistance curve. The table says how long the crack was then.
- Without the constants of an elastic material Studio cannot see damage below your limit. K is derived from J with one formula and has no
  modes. With plastic flow at the distances J needs the work of the stress, and for a crack that has grown it depends on the
  distance and is often refused. This was checked for a crack that does not grow only. A crack that grows at 0.3 of the speed of shear waves or more has a J only when the run names the
  velocities. Without them Studio takes the speed from the steps, and cannot tell it when the run has one step or no times.
- A hole or another side of the part beside or ahead of the crack must stay outside of all distances, so near a hole there is often no J.
- J has no loads on the faces of the crack. A pressure of 5 % of the load made J 3 % too low in one plate. Studio sees such forces at the
  nodes, says from 1 % on by how much they would change J, and gives no J from 5 % on.
- In a half model a step without a load has no J, unless the direction of growth is given. Studio cannot see from the mesh that a front in a flat
  outer face belongs to a half model, nor whether the answer is right.
- The memory and the time that Studio names before J are rough. All nodes and the stress of all elements are read in each step.
- The check of the units in "Toughness JIc" is that of the names. Whether the force is that of the whole specimen, and the
  displacement that of the load, only the user knows. Studio names a first slope that is more than 5 % off the calculated one, and
  gives no JIc above 20 %. A first step that is already plastic is refused by this too: save more steps at the start.
- JIc needs a curve that starts where the crack has not grown, within 0.02 mm. A measured curve that begins later has none.
- Studio knows the extension of a followed crack by the name of its column, also in a csv file. A column of another program with such
  a name, as "length" or "tip x", needs another one to be taken as an extension.
- When the crack front is said to be uniform, the rules for the front compare nothing. An extension that Studio measures
  begins with the first step in which the crack was long enough, so earlier growth is missing in JIc.
- J of a test from force and displacement needs the displacement of the load, not the opening of the crack mouth, and
  the crack size at each step. Large steps of growth make J less accurate; Studio says so above 1 % of the ligament.
- Jobs on clusters need a cluster program with the commands of `docs/cluster-runner.md`. They were tried with
  pretended clusters on one computer only, not with a real one. Sending a case needs a NumerixWeave with the command `bundle`, and was tried with a stand-in for it too. Studio
  does not check what is in a folder that you prepared.
- The lock file in a packed case shows names of folders of your computer. Studio says so before it is sent.
- The input files of a case have to be beside it, or be found by the case tools of NumerixWeave without Studio's help. Otherwise the
  case is not frozen, and Studio shows the reason.
- The approval of a run protects against mistakes, not against a program with access to your account: it is not signed.
- The cluster program runs with your rights, and Studio does not lock it in. Studio checks its answers, but a program that lies about
  the job file or the state of a job cannot be found out.
- That one click never makes two jobs depends on the cluster program too, which has to find the job of an attempt that broke off.
- Studio's own agent has no way to submit, cancel or fetch a job. An assistant with its own terminal, outside of Studio, can start
  the cluster program itself.
- A file that is still being written can be cut off when results are fetched before the job has ended. Studio says so in the
  notes of the run, but cannot tell which file it is.
- "Take what is there" relies on what the cluster program says about missing results and their size. When it cannot tell the size, a
  transfer that broke off looks the same as results that are missing, and the run says so.
- A fetch that was stopped goes on with the files that are not whole yet. A program may begin a large file again.
- A fetch that cannot go on leaves its hidden folder `.nw-fetch-…` in the results folder, because Studio deletes no results. When Studio
  itself is killed, the cluster program can go on until it ends.
- When the results folder is not available, for example on a drive that is not
  connected, Studio says so and keeps the results of that session in a temporary
  folder, which is removed when Studio closes or restarts its service.
- GPU behavior and large research cases require their normal app-specific
  validation; Studio's own tests use small in-tree CPU fixtures.
