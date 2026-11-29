# Expert-editor round-trip contract

> **Status:** normative. It rules out action at a distance between workflow
> state and expert edits.
>
> **Code anchor:** `src/workflows/expert_editor_bridge.ts`
> (`EXPERT_EDITOR_CONTRACT_DOC` points back at this file).

## Why this exists

In the workflow-first GUI the **main UX is the curated step cards**
(`src/workflows/steps/*_step.ts`). The complete schema-driven
`form_renderer.ts` is the *expert / fallback* editor: the full, un-curated form
a power user can drop into, reached only through the `expert_editor_bridge`.

Two editors (curated steps + expert form) plus a live YAML preview could each
hold their own copy of the config and drift. This contract states the single
representation everyone edits, and who wins when representations disagree — so no
edit silently overrides another at a distance.

## The two representations

| # | Representation | Type / home | Role |
|---|---|---|---|
| 1 | **Workflow state** | `WorkflowAppState.formState` (`src/workflows/workflow_types.ts`) — a nested JS config dict | **Single source of truth (SSOT).** Every editor mutates *this one object*. |
| 2 | **Raw YAML** | `ValidateResponse.yaml` (a string), rendered read-only by `yaml_pane.ts` in the YAML inspector tab | **Derived, read-only projection** of the SSOT, produced by the backend serializer. |

There is exactly **one** `formState` object per app session. The curated steps and
the expert editor read and write *the same reference* — they are two views over
one config tree, never two copies.

## Data flow (who reads, who writes)

```
  curated steps  ─┐
                  ├─(JSON Patch)──────►  DocumentStore ──provider evaluate/render──► service
  expert editor  ─┘        (SSOT)                                                   │
   (form_renderer                                                                   │ canonical YAML
    via the bridge)                                                                 ▼
                                                          nw:validated  ─►  YAML inspector tab
                                                        (ValidateResponse.yaml)   (read-only <pre>)
```

1. An edit in either editor produces JSON Patch operations against the shared
   `DocumentStore`, then schedules provider evaluation.
2. The provider render route is the only YAML serializer. It returns canonical
   YAML for the current authored document.
3. `expert_editor_bridge.projectValidatedYaml` dispatches that response on the
   `nw:validated` event; `yaml_pane.initYamlPane` (wrapped by the YAML inspector
   tab) re-renders the read-only `<pre>`. **The YAML tab always reflects the last
   validated `formState`.**

The YAML preview is therefore a *pure function of the SSOT*, refreshed on every
validate. It is never itself an input.

## Conflict resolution — who wins

**Workflow state (`formState`) always wins. Raw YAML never silently overrides
state.**

- The YAML preview is **read-only**. There is no keystroke-level "edit the YAML
  text and merge it back field-by-field" path; that path would be exactly the
  action at a distance this contract rules out.
- Because YAML is only ever *derived* from `formState`, a "conflict" in the
  bidirectional sense cannot arise during editing: the YAML you see is, by
  construction, the serialization of the state you are editing.
- `expert_editor_bridge.CONFLICT_WINNER === "workflow_state"` pins this in code.

### The one explicit state-from-YAML path

A user *can* bring a document into the session — **File → Open** (`menu://open` →
recognize / parse / evaluate in `main.ts`). This is deliberately coarse:

- It **replaces the entire `formState`** with the loaded config (`main.ts`'s
  `loadConfigIntoForm` deep-clones and swaps the whole tree), then re-renders and
  re-validates.
- It is a **user-initiated, whole-document** action — never a background,
  field-level merge. There is no ambiguity about which field won, because the
  whole document was replaced by explicit user choice.

So the only YAML→state transfer is an atomic, opt-in replace; every other moment,
state→YAML is the only direction.

## Round-trip losslessness

`state → YAML → state` is lossless:

- **state → YAML:** the backend serializes the *complete* `formState`; nothing in
  the config dict is dropped.
- **YAML → state:** only via the explicit whole-document replace above, which
  round-trips the config the backend just parsed.

At the *editor* boundary the expert editor is also lossless over the SSOT: because
`form_renderer` walks the spec recursively, its `FormBinding.pathIndex` exposes
**every** leaf of the config as an editable control bound to `formState`. No field
is hidden from the expert surface, and every expert edit lands on the shared SSOT
object (not a copy). The curated steps intentionally expose only a *subset* of the
same tree — the expert editor is the escape hatch that reaches the rest.

## Where the contract is enforced

| Guarantee | Enforced by |
|---|---|
| One `formState`, mutated in place by both editors | `expert_editor_bridge.mountExpertEditor` renders `form_renderer` over the shell's own `formState` |
| YAML is derived-only, refreshed per validate | `expert_editor_bridge.projectValidatedYaml` → `nw:validated` → `yaml_pane.initYamlPane` |
| State wins; no silent YAML→state write | `CONFLICT_WINNER`; the YAML pane renders a read-only `<pre>` and exposes no write-back |
| Only explicit, whole-document open → state | `main.ts` `handleOpenDocument` → recognize/parse/evaluate → DocumentStore replace |
| Expert editor is lossless over the SSOT | `form_renderer` `pathIndex` covers every config leaf |
