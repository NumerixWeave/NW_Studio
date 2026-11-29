import type { WidgetFactory } from "../widget_contract.ts";
import { assignmentMatrixFactory } from "./assignment_matrix.ts";
import { collectionCardFactory } from "./collection_card.ts";
import { facePolicyFactory } from "./face_policy.ts";
import { fieldGroupFactory } from "./field_group.ts";
import { keyValueTableFactory } from "./key_value_table.ts";
import { resourceInspectorFactory } from "./resource_inspector.ts";
import { aliasPickerFactory, resourcePickerFactory } from "./resource_picker.ts";
import { resourceReferenceFactory } from "./resource_reference.ts";
import { runPanelFactory } from "./run_panel.ts";
import { tensorFactory, vectorFactory } from "./vector_tensor.ts";

/** Built-in factories. Aliases share an implementation; they are not plugin slots. */
export const BUILTIN_WIDGET_FACTORIES: readonly WidgetFactory[] = [
  fieldGroupFactory,
  collectionCardFactory,
  facePolicyFactory,
  vectorFactory,
  tensorFactory,
  keyValueTableFactory,
  assignmentMatrixFactory,
  resourceReferenceFactory,
  resourcePickerFactory,
  aliasPickerFactory("file-picker"),
  resourceInspectorFactory,
  runPanelFactory,
];

export const BUILTIN_WIDGET_IDS: readonly string[] = BUILTIN_WIDGET_FACTORIES.map(
  (factory) => `${factory.name}@${factory.major}`
);
