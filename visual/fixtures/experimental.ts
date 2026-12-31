/** Schema with optional blocks and experimental markers, shaped like a provider's. */

import type { JsonSchema } from "../../src/schema/schema_types.ts";
import type { FormState } from "../../src/types.ts";

export const experimentalSchema: JsonSchema = {
  type: "object",
  title: "SimConfig",
  required: ["name"],
  properties: {
    name: { type: "string", title: "Name" },
    allow_experimental: {
      type: "boolean",
      default: false,
      title: "Allow Experimental",
      description: "Permit options that may change in any release.",
    },
    materials: { type: "array", title: "Materials", items: { $ref: "#/$defs/Material" } },
    contact: {
      anyOf: [{ $ref: "#/$defs/Contact" }, { type: "null" }],
      default: null,
      description: "Rigid rollers pressed on the surface.",
    },
    solver: { $ref: "#/$defs/Solver" },
  },
  $defs: {
    Material: {
      type: "object",
      title: "MaterialConfig",
      properties: {
        id: { type: "integer", title: "Id" },
        type: { type: "string", title: "Type" },
        Elastic: {
          anyOf: [{ $ref: "#/$defs/Elastic" }, { type: "null" }],
          default: null,
          description: "Isotropic elasticity.",
        },
        Law: {
          anyOf: [{ $ref: "#/$defs/Law" }, { type: "null" }],
          default: null,
          maturity: "experimental",
          description: "A law with its own state.",
        },
      },
    },
    Elastic: {
      type: "object",
      title: "ElasticParams",
      properties: { E: { type: "number", title: "E" }, nu: { type: "number", title: "Nu" } },
    },
    Law: {
      type: "object",
      title: "LawConfig",
      required: ["name"],
      properties: {
        name: { type: "string", title: "Name", description: "Name of a registered or installed law." },
        params: { type: "object", title: "Params", additionalProperties: true },
      },
    },
    Contact: {
      type: "object",
      title: "ContactConfig",
      properties: {
        rollers: { type: "array", title: "Rollers", items: { type: "number" }, maturity: "experimental" },
      },
    },
    Solver: {
      type: "object",
      title: "SolverConfig",
      properties: {
        linear_solver: {
          enum: ["cg", "gmres", "direct"],
          default: "cg",
          title: "Linear Solver",
          experimental_values: ["direct"],
        },
      },
    },
  },
};

export const experimentalConfig: FormState = {
  name: "user_law_bar",
  materials: [{ id: 1, type: "Law", Law: { name: "Chaboche", params: { E: 200000000000 } } }],
  solver: { linear_solver: "direct" },
};
