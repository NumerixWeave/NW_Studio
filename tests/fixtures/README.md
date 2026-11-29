# Test fixtures — guided-workflow presentation

`gui_workflow_catalog.json` and `gui_constraint_manifest.json` are frozen,
self-contained inputs for presentation-level scenario tests of the no-profile
guided steps. They are not a service contract or production data source.

Production Studio authoring consumes provider-owned profiles, catalogs,
schemas, and evaluation results through the versioned capability protocol. No
test in this repository reads a sibling NumerixWeave checkout.

If these scenarios are retired, delete the fixtures with
their consumers. Do not recreate a cross-repository drift check or copy a
provider implementation into Studio.
