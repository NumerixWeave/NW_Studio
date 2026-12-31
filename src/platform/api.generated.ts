/**
 * DO NOT EDIT.
 *
 * Generated from protocol/openapi-v1.json by scripts/generate_api_client.mjs.
 * Shared NumerixWeave capability-protocol types only. Re-run `pnpm generate:api`.
 */

export interface paths {
    "/api/apps": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** List installed capability providers without importing implementations */
        get: operations["listCapabilityProviders"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/apps/{app_id}/catalogs": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Get Catalogs */
        get: operations["getCapabilityProviderCatalogs"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/apps/{app_id}/documents/check": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Check Document */
        post: operations["checkDocument"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/apps/{app_id}/documents/evaluate": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Evaluate Document */
        post: operations["evaluateDocument"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/apps/{app_id}/documents/migrate": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Migrate Document */
        post: operations["migrateDocument"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/apps/{app_id}/documents/normalize": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Normalize Document */
        post: operations["normalizeDocument"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/apps/{app_id}/documents/parse": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Parse Document */
        post: operations["parseDocument"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/apps/{app_id}/documents/render": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Render Document */
        post: operations["renderDocument"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/apps/{app_id}/manifest": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Get Manifest */
        get: operations["getCapabilityProviderManifest"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/apps/{app_id}/operations": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** List Operations */
        get: operations["listOperations"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/apps/{app_id}/operations/{operation_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Invoke Operation */
        post: operations["invokeOperation"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/apps/{app_id}/presentation": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Get Presentation */
        get: operations["getCapabilityProviderPresentation"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/apps/{app_id}/run-options": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Run options of an app on this machine; refresh asks the machine again */
        get: operations["getCapabilityProviderRunOptions"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/apps/{app_id}/schemas": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Get Schemas */
        get: operations["getCapabilityProviderSchemas"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/apps/{app_id}/templates": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Get Templates */
        get: operations["getCapabilityProviderTemplates"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/apps/{app_id}/workflows": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Get Workflows */
        get: operations["getCapabilityProviderWorkflows"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/documents/recognize": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Recognize Document */
        post: operations["recognizeDocument"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/healthz": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Capability-service liveness and protocol version */
        get: operations["getCapabilityServiceHealth"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/runs": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Start Run */
        post: operations["startCapabilityRun"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/runs/{run_id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Run Status */
        get: operations["getCapabilityRunStatus"];
        put?: never;
        post?: never;
        /** Cancel Run */
        delete: operations["cancelCapabilityRun"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/runs/{run_id}/events": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Run Events */
        get: operations["streamCapabilityRunEvents"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/runs/artifacts/resolve": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Resolve Run Artifact
         * @description Project an opaque completed-run artifact handle to one contained path.
         */
        post: operations["resolveCapabilityRunArtifact"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/system": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Authenticated capability-service metadata */
        get: operations["getCapabilityServiceMetadata"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
}
export type webhooks = Record<string, never>;
export interface components {
    schemas: {
        /**
         * ActionRef
         * @description A named action a page offers. Points at an operation; carries no code.
         */
        ActionRef: {
            /** Action Id */
            action_id: string;
            /**
             * Confirm
             * @default false
             */
            confirm: boolean;
            /**
             * Operation Id
             * @default
             */
            operation_id: string;
            /**
             * Requires Capability
             * @default
             */
            requires_capability: string;
            /** Title */
            title: string;
        } & {
            [key: string]: unknown;
        };
        /**
         * AddOperation
         * @description Insert into an array (index or ``-``) or set an object member.
         */
        AddOperation: {
            /**
             * @description discriminator enum property added by openapi-typescript
             * @enum {string}
             */
            op: "add";
            /** Path */
            path: string;
            /** Value */
            value: unknown;
        } & {
            [key: string]: unknown;
        };
        /**
         * AppInventory
         * @description Everything discovered in one workspace environment.
         */
        AppInventory: {
            /**
             * Apps
             * @default []
             */
            apps: components["schemas"]["InstalledApp"][];
        } & {
            [key: string]: unknown;
        };
        /**
         * AppManifest
         * @description Everything a client needs to interpret an application generically.
         */
        AppManifest: {
            /** App Id */
            app_id: string;
            /**
             * Authoring Profile Id
             * @default
             */
            authoring_profile_id: string;
            /**
             * Capabilities
             * @default []
             */
            capabilities: components["schemas"]["CapabilitySpec"][];
            /**
             * Description
             * @default
             */
            description: string;
            /** Document Formats */
            document_formats: components["schemas"]["SourceFormat"][];
            /** Document Schemas */
            document_schemas: components["schemas"]["SchemaRef"][];
            provider: components["schemas"]["ProviderDescriptor"];
            /** Title */
            title: string;
            versions: components["schemas"]["DomainVersions"];
        } & {
            [key: string]: unknown;
        };
        /**
         * AppStatus
         * @description What a client may do with this app right now. Closed vocabulary.
         * @enum {string}
         */
        AppStatus: "ready" | "authoring_only" | "degraded" | "unavailable";
        /**
         * ArtifactDeclaration
         * @description A file the run is expected to produce, declared up front so it gets collected.
         */
        ArtifactDeclaration: {
            /**
             * Media Type
             * @default
             */
            media_type: string;
            /** Name */
            name: string;
            /**
             * Optional
             * @default true
             */
            optional: boolean;
            /** Path */
            path: string;
        } & {
            [key: string]: unknown;
        };
        /**
         * AuthoringBlock
         * @description A bounded group of fields — the "field group" of D-008.
         */
        AuthoringBlock: {
            /**
             * Completion
             * @default []
             */
            completion: components["schemas"]["CompletionHint"][];
            /**
             * Description
             * @default
             */
            description: string;
            /** @default common */
            exposure: components["schemas"]["ExposureLevel"];
            /** Fields */
            fields: components["schemas"]["AuthoringField"][];
            /** Id */
            id: string;
            /** Title */
            title: string;
            /**
             * Visible When
             * @default null
             */
            visible_when: (components["schemas"]["Comparison"] | components["schemas"]["ConditionGroup"] | components["schemas"]["ConditionNot"]) | null;
        } & {
            [key: string]: unknown;
        };
        /**
         * AuthoringField
         * @description One editable location in the authored document.
         */
        AuthoringField: {
            /**
             * Catalog Id
             * @default
             */
            catalog_id: string;
            /**
             * Description
             * @default
             */
            description: string;
            /**
             * Enabled When
             * @default null
             */
            enabled_when: (components["schemas"]["Comparison"] | components["schemas"]["ConditionGroup"] | components["schemas"]["ConditionNot"]) | null;
            /** @default common */
            exposure: components["schemas"]["ExposureLevel"];
            /** Label */
            label: string;
            /** Pointer */
            pointer: string;
            /**
             * Visible When
             * @default null
             */
            visible_when: (components["schemas"]["Comparison"] | components["schemas"]["ConditionGroup"] | components["schemas"]["ConditionNot"]) | null;
            /** @default null */
            widget: components["schemas"]["WidgetRef"] | null;
        } & {
            [key: string]: unknown;
        };
        /**
         * AuthoringPage
         * @description A page of blocks, plus the questions asked and the actions offered on it.
         */
        AuthoringPage: {
            /**
             * Actions
             * @default []
             */
            actions: components["schemas"]["ActionRef"][];
            /** Blocks */
            blocks: components["schemas"]["AuthoringBlock"][];
            /**
             * Description
             * @default
             */
            description: string;
            /** Id */
            id: string;
            /**
             * Questions
             * @default []
             */
            questions: components["schemas"]["AuthoringQuestion"][];
            /**
             * Questions Unmatched
             * @default
             */
            questions_unmatched: string;
            /** Title */
            title: string;
            /**
             * Visible When
             * @default null
             */
            visible_when: (components["schemas"]["Comparison"] | components["schemas"]["ConditionGroup"] | components["schemas"]["ConditionNot"]) | null;
        } & {
            [key: string]: unknown;
        };
        /**
         * AuthoringProfile
         * @description The versioned authoring data for one application.
         */
        AuthoringProfile: {
            /** App Id */
            app_id: string;
            document_schema: components["schemas"]["SchemaRef"];
            profile_version: components["schemas"]["SemanticVersion"];
            /** Views */
            views: components["schemas"]["AuthoringView"][];
            widget_vocabulary_version: components["schemas"]["SemanticVersion"];
        } & {
            [key: string]: unknown;
        };
        /**
         * AuthoringQuestion
         * @description A question about the user's problem; the answers of a page choose a workflow.
         *
         *     ``Workflow.answers`` lists the option ids that lead to a workflow, by question id.
         */
        AuthoringQuestion: {
            /** Id */
            id: string;
            /** Options */
            options: components["schemas"]["QuestionOption"][];
            /** Text */
            text: string;
        } & {
            [key: string]: unknown;
        };
        /**
         * AuthoringView
         * @description One coherent authoring flow (for example "set up a case").
         */
        AuthoringView: {
            /**
             * Description
             * @default
             */
            description: string;
            /** Id */
            id: string;
            /** Pages */
            pages: components["schemas"]["AuthoringPage"][];
            /** Title */
            title: string;
        } & {
            [key: string]: unknown;
        };
        /**
         * CapabilitySpec
         * @description One capability an application declares, with its own contract version.
         */
        CapabilitySpec: {
            /**
             * Available
             * @default true
             */
            available: boolean;
            contract_version: components["schemas"]["SemanticVersion"];
            /** Details */
            details?: {
                [key: string]: unknown;
            };
            /** Id */
            id: string;
            /** @default null */
            input_schema: components["schemas"]["SchemaRef"] | null;
            /** @default stable */
            maturity: components["schemas"]["SupportMaturity"];
            /** @default null */
            output_schema: components["schemas"]["SchemaRef"] | null;
            /** Title */
            title: string;
            /**
             * Unavailable Reason
             * @default
             */
            unavailable_reason: string;
        } & {
            [key: string]: unknown;
        };
        /**
         * CaseCheck
         * @description ``valid`` means that the structure and the values are right. ``ready`` means that the
         *     input files are there as well and the application can run the case. Neither means that the
         *     physics is right.
         */
        CaseCheck: {
            /** App Id */
            app_id: string;
            /**
             * Findings
             * @default []
             */
            findings: components["schemas"]["CaseFinding"][];
            /**
             * Inputs
             * @default []
             */
            inputs: components["schemas"]["CaseInput"][];
            /** Ready */
            ready: boolean;
            /** Sha256 */
            sha256: string;
            /**
             * Supported Study
             * @default
             */
            supported_study: string;
            /** Valid */
            valid: boolean;
        };
        /** CaseFinding */
        CaseFinding: {
            /** Code */
            code: string;
            /**
             * Folder
             * @default
             */
            folder: string;
            level: components["schemas"]["FindingLevel"];
            /** Line */
            line?: number | null;
            /** Message */
            message: string;
            patch?: components["schemas"]["JsonPatch"] | null;
            /**
             * Pointer
             * @default
             */
            pointer: string;
            /**
             * Scope
             * @default document
             */
            scope: string;
        };
        /**
         * CaseInput
         * @description One file that the case reads.
         */
        CaseInput: {
            /** Authored */
            authored: string;
            /** Exists */
            exists: boolean;
            /** Pointer */
            pointer: string;
            /** Resolved */
            resolved: string;
        };
        /**
         * Catalog
         * @description A revisioned list of choices, resolved at runtime rather than hard-coded.
         */
        Catalog: {
            /**
             * Description
             * @default
             */
            description: string;
            /**
             * Entries
             * @default []
             */
            entries: components["schemas"]["CatalogEntry"][];
            /** Id */
            id: string;
            /** @default null */
            parameter_schema: components["schemas"]["SchemaRef"] | null;
            /** Revision */
            revision: string;
            /** Title */
            title: string;
        } & {
            [key: string]: unknown;
        };
        /**
         * CatalogEntry
         * @description One choice. ``value`` is the JSON that lands in the document.
         */
        CatalogEntry: {
            /**
             * Available
             * @default true
             */
            available: boolean;
            /**
             * Description
             * @default
             */
            description: string;
            /**
             * Evidence
             * @default []
             */
            evidence: components["schemas"]["EvidenceRef"][];
            /** Label */
            label: string;
            /**
             * Unavailable Reason
             * @default
             */
            unavailable_reason: string;
            /** Value */
            value: unknown;
        } & {
            [key: string]: unknown;
        };
        /** CheckRequest */
        CheckRequest: {
            /** Content */
            content: string;
            options?: components["schemas"]["RunOptions"] | null;
            source: components["schemas"]["DocumentSource"];
        };
        /**
         * Comparison
         * @description One pointer against one JSON scalar (or a list of them, for ``in``).
         */
        Comparison: {
            /**
             * @description discriminator enum property added by openapi-typescript
             * @enum {string}
             */
            op: "equals" | "exists" | "in" | "not_equals" | "not_exists" | "not_in";
            /** Pointer */
            pointer: string;
            /**
             * Value
             * @default null
             */
            value: unknown;
        } & {
            [key: string]: unknown;
        };
        /**
         * CompatibilityPredicate
         * @description Which installations a template or workflow applies to.
         */
        CompatibilityPredicate: {
            /**
             * App Id
             * @default
             */
            app_id: string;
            /**
             * Required Capabilities
             * @default []
             */
            required_capabilities: string[];
            /** @default null */
            schema_version: components["schemas"]["CompatibilityRange"] | null;
        } & {
            [key: string]: unknown;
        };
        /**
         * CompatibilityRange
         * @description Inclusive-min range for one domain.
         *
         *     A provided version is compatible when it shares ``min_inclusive.major``,
         *     is at least ``min_inclusive``, and (if set) is strictly below
         *     ``max_exclusive``. A missing ``max_exclusive`` is open-ended inside that
         *     major. Different majors are never in range.
         */
        CompatibilityRange: {
            domain: components["schemas"]["VersionDomain"];
            /** @default null */
            max_exclusive: components["schemas"]["SemanticVersion"] | null;
            min_inclusive: components["schemas"]["SemanticVersion"];
        } & {
            [key: string]: unknown;
        };
        /**
         * CompletionHint
         * @description What still has to be filled in before a block or page is done.
         */
        CompletionHint: {
            /** Message */
            message: string;
            /** Pointer */
            pointer: string;
            /**
             * Required
             * @default true
             */
            required: boolean;
        } & {
            [key: string]: unknown;
        };
        /**
         * ConditionGroup
         * @description ``all_of`` / ``any_of`` over a bounded number of conditions.
         */
        ConditionGroup: {
            /** Conditions */
            conditions: (components["schemas"]["Comparison"] | components["schemas"]["ConditionGroup"] | components["schemas"]["ConditionNot"])[];
            /**
             * @description discriminator enum property added by openapi-typescript
             * @enum {string}
             */
            op: "all_of" | "any_of";
        } & {
            [key: string]: unknown;
        };
        /**
         * ConditionNot
         * @description Negation of exactly one condition.
         */
        ConditionNot: {
            /** Condition */
            condition: components["schemas"]["Comparison"] | components["schemas"]["ConditionGroup"] | components["schemas"]["ConditionNot"];
            /**
             * @description discriminator enum property added by openapi-typescript
             * @enum {string}
             */
            op: "not";
        } & {
            [key: string]: unknown;
        };
        /**
         * Diagnostic
         * @description One finding about one document.
         */
        Diagnostic: {
            /** Code */
            code: string;
            /** Details */
            details?: {
                [key: string]: unknown;
            };
            /**
             * Fixes
             * @default []
             */
            fixes: components["schemas"]["SuggestedFix"][];
            /** Message */
            message: string;
            /**
             * Normalized Pointer
             * @default null
             */
            normalized_pointer: string | null;
            /**
             * Pointer
             * @default
             */
            pointer: string;
            severity: components["schemas"]["Severity"];
            source: components["schemas"]["DiagnosticSource"];
            /** @default null */
            span: components["schemas"]["SourceSpan"] | null;
        } & {
            [key: string]: unknown;
        };
        /**
         * DiagnosticSource
         * @description Who produced it. D-007 lives here: schema validity is not runtime support.
         * @enum {string}
         */
        DiagnosticSource: "schema" | "provider" | "migration" | "service";
        /**
         * DocumentBody
         * @description A whole starting document.
         */
        DocumentBody: {
            /** Document */
            document: unknown;
            /**
             * @description discriminator enum property added by openapi-typescript
             * @enum {string}
             */
            kind: "document";
        } & {
            [key: string]: unknown;
        };
        /**
         * DocumentEnvelope
         * @description One document, in both of its forms, with its identity attached.
         */
        DocumentEnvelope: {
            /** App Id */
            app_id: string;
            /** Authored */
            authored: unknown;
            /**
             * Normalized
             * @default null
             */
            normalized: unknown;
            /**
             * Provider Revision
             * @default
             */
            provider_revision: string;
            /** Schema Id */
            schema_id: string;
            schema_version: components["schemas"]["SemanticVersion"];
            /** @default null */
            source: components["schemas"]["DocumentSource"] | null;
        } & {
            [key: string]: unknown;
        };
        /**
         * DocumentEnvelope
         * @description One document, in both of its forms, with its identity attached.
         */
        "DocumentEnvelope-Input": {
            /** App Id */
            app_id: string;
            /** Authored */
            authored: unknown;
            /** Normalized */
            normalized?: unknown;
            /**
             * Provider Revision
             * @default
             */
            provider_revision: string;
            /** Schema Id */
            schema_id: string;
            schema_version: components["schemas"]["SemanticVersion"];
            source?: components["schemas"]["DocumentSource"] | null;
        } & {
            [key: string]: unknown;
        };
        /**
         * DocumentEnvelope
         * @description One document, in both of its forms, with its identity attached.
         */
        "DocumentEnvelope-Output": {
            /** App Id */
            app_id: string;
            /** Authored */
            authored: unknown;
            /** Normalized */
            normalized?: unknown;
            /**
             * Provider Revision
             * @default
             */
            provider_revision: string;
            /** Schema Id */
            schema_id: string;
            schema_version: components["schemas"]["SemanticVersion"];
            source?: components["schemas"]["DocumentSource"] | null;
        } & {
            [key: string]: unknown;
        };
        /** DocumentRequest */
        DocumentRequest: {
            document: components["schemas"]["DocumentEnvelope-Input"];
        };
        /**
         * DocumentSource
         * @description Where the authored bytes came from. ``path`` is empty for an unsaved buffer.
         */
        DocumentSource: {
            /**
             * Byte Length
             * @default null
             */
            byte_length: number | null;
            format: components["schemas"]["SourceFormat"];
            /**
             * Path
             * @default
             */
            path: string;
            /**
             * Sha256
             * @default
             */
            sha256: string;
        } & {
            [key: string]: unknown;
        };
        /**
         * DomainVersions
         * @description All six domain versions, stored as separate fields on purpose.
         *
         *     Bumping one field must not require bumping the others. There is no
         *     combined version field.
         */
        DomainVersions: {
            authoring_profile: components["schemas"]["SemanticVersion"];
            document_schema: components["schemas"]["SemanticVersion"];
            protocol: components["schemas"]["SemanticVersion"];
            provider: components["schemas"]["SemanticVersion"];
            run_event: components["schemas"]["SemanticVersion"];
            widget: components["schemas"]["SemanticVersion"];
        } & {
            [key: string]: unknown;
        };
        /**
         * EnvEntry
         * @description One environment variable, set explicitly rather than inherited by accident.
         */
        EnvEntry: {
            /** Name */
            name: string;
            /** Value */
            value: string;
        } & {
            [key: string]: unknown;
        };
        /**
         * ErrorEnvelope
         * @description Stable failure envelope: code, message, pointer, details, producer, hints.
         */
        ErrorEnvelope: {
            /** Code */
            code: string;
            /** Details */
            details?: {
                [key: string]: unknown;
            };
            /** Message */
            message: string;
            /**
             * Pointer
             * @default
             */
            pointer: string;
            producer_version: components["schemas"]["SemanticVersion"];
            /**
             * Recovery Hints
             * @default []
             */
            recovery_hints: components["schemas"]["RecoveryHint"][];
        } & {
            [key: string]: unknown;
        };
        /**
         * EvaluationResult
         * @description Structural validity, runtime support, and how to fix what is wrong.
         */
        EvaluationResult: {
            /**
             * Diagnostics
             * @default []
             */
            diagnostics: components["schemas"]["Diagnostic"][];
            document: components["schemas"]["DocumentEnvelope"];
            /**
             * Suggested Fixes
             * @default []
             */
            suggested_fixes: components["schemas"]["SuggestedFix"][];
            /**
             * Ui State
             * @default []
             */
            ui_state: components["schemas"]["UiStateRef"][];
            /** Valid */
            valid: boolean;
        } & {
            [key: string]: unknown;
        };
        /**
         * EvidenceKind
         * @description Where a claim comes from. Closed vocabulary.
         * @enum {string}
         */
        EvidenceKind: "demo" | "document" | "lesson" | "test" | "benchmark" | "publication";
        /**
         * EvidenceRef
         * @description A citation for a catalog entry, template, or workflow.
         */
        EvidenceRef: {
            kind: components["schemas"]["EvidenceKind"];
            /**
             * Note
             * @default
             */
            note: string;
            /** Reference */
            reference: string;
        } & {
            [key: string]: unknown;
        };
        /**
         * ExposureLevel
         * @description How prominent a field or block is. Semantic emphasis, not styling.
         * @enum {string}
         */
        ExposureLevel: "essential" | "common" | "advanced" | "expert";
        /**
         * FallbackPolicy
         * @description What a client does when it does not know a widget (D-012).
         * @enum {string}
         */
        FallbackPolicy: "optional" | "mandatory";
        /**
         * FindingLevel
         * @description What a finding asks of the engineer.
         * @enum {string}
         */
        FindingLevel: "block" | "ask" | "warn" | "suggest";
        /**
         * HealthResponse
         * @description Unauthenticated liveness and protocol-major negotiation payload.
         */
        HealthResponse: {
            /**
             * @default {
             *       "major": 1,
             *       "minor": 4,
             *       "patch": 0
             *     }
             */
            protocol_version: components["schemas"]["SemanticVersion"];
            /**
             * Service
             * @default NumerixWeave capability service
             */
            service: string;
            /**
             * Status
             * @default ok
             */
            status: string;
        };
        /** HTTPValidationError */
        HTTPValidationError: {
            /** Detail */
            detail?: components["schemas"]["ValidationError"][];
        };
        /**
         * InstalledApp
         * @description One row of the inventory, including the rows that are bad news.
         */
        InstalledApp: {
            /** App Id */
            app_id: string;
            /** @default null */
            descriptor: components["schemas"]["ProviderDescriptor"] | null;
            /** @default null */
            error: components["schemas"]["ErrorEnvelope"] | null;
            /** @default ok */
            health: components["schemas"]["ProviderHealth"];
            /**
             * Label
             * @default
             */
            label: string;
            /** @default null */
            manifest: components["schemas"]["AppManifest"] | null;
            /** @default null */
            provenance: components["schemas"]["ProviderProvenance"] | null;
            /**
             * Reason
             * @default
             */
            reason: string;
            /** @default null */
            state: components["schemas"]["ProviderState"] | null;
            status: components["schemas"]["AppStatus"];
        } & {
            [key: string]: unknown;
        };
        /**
         * JsonPatch
         * @description A JSON Patch document: a bare JSON array of operations, as in RFC 6902.
         * @default []
         */
        JsonPatch: (components["schemas"]["AddOperation"] | components["schemas"]["RemoveOperation"] | components["schemas"]["ReplaceOperation"] | components["schemas"]["TestOperation"])[];
        /**
         * LogStream
         * @enum {string}
         */
        LogStream: "stdout" | "stderr";
        /**
         * MachineFacts
         * @description What the choices were derived from.
         */
        MachineFacts: {
            /** Cpu Count */
            cpu_count: number;
            /** Gpu Count */
            gpu_count: number;
            /**
             * Gpu Source
             * @enum {string}
             */
            gpu_source: "mask" | "nvidia-smi" | "none";
            /** Platform */
            platform: string;
            /** Torch Installed */
            torch_installed: boolean;
            /**
             * Tree Stop
             * @default false
             */
            tree_stop: boolean;
        } & {
            [key: string]: unknown;
        };
        /**
         * MigrationOutcome
         * @description Closed vocabulary.
         * @enum {string}
         */
        MigrationOutcome: "unchanged" | "migrated" | "unsupported";
        /** MigrationRequest */
        MigrationRequest: {
            document: components["schemas"]["DocumentEnvelope-Input"];
            target_version: components["schemas"]["SemanticVersion"];
        };
        /**
         * MigrationResult
         * @description The outcome of one migration attempt.
         */
        MigrationResult: {
            /** @default null */
            document: components["schemas"]["DocumentEnvelope"] | null;
            /** @default null */
            error: components["schemas"]["ErrorEnvelope"] | null;
            /** From App Id */
            from_app_id: string;
            from_version: components["schemas"]["SemanticVersion"];
            /**
             * Identity Change Reason
             * @default
             */
            identity_change_reason: string;
            /**
             * Lossless
             * @default true
             */
            lossless: boolean;
            outcome: components["schemas"]["MigrationOutcome"];
            /** @default null */
            patch: components["schemas"]["JsonPatch"] | null;
            /** To App Id */
            to_app_id: string;
            to_version: components["schemas"]["SemanticVersion"];
            /**
             * Warnings
             * @default []
             */
            warnings: components["schemas"]["Diagnostic"][];
        } & {
            [key: string]: unknown;
        };
        /** OperationInvocationBody */
        OperationInvocationBody: {
            /**
             * Allow Side Effects
             * @default false
             */
            allow_side_effects: boolean;
            /** Input */
            input?: unknown;
        };
        /**
         * OperationRequest
         * @description What a client sends to invoke an operation.
         */
        OperationRequest: {
            /** App Id */
            app_id: string;
            /**
             * Input
             * @default null
             */
            input: unknown;
            /** Operation Id */
            operation_id: string;
        } & {
            [key: string]: unknown;
        };
        /**
         * OperationResult
         * @description What comes back. A failure carries an envelope, not an empty success.
         */
        OperationResult: {
            /**
             * Diagnostics
             * @default []
             */
            diagnostics: components["schemas"]["Diagnostic"][];
            /** @default null */
            error: components["schemas"]["ErrorEnvelope"] | null;
            /** @default null */
            inspection: components["schemas"]["ResourceInspection"] | null;
            /** Ok */
            ok: boolean;
            /** Operation Id */
            operation_id: string;
            /**
             * Output
             * @default null
             */
            output: unknown;
        } & {
            [key: string]: unknown;
        };
        /**
         * OperationSafety
         * @description Whether invoking it can change the user's workspace. Closed vocabulary.
         * @enum {string}
         */
        OperationSafety: "read_only" | "mutates_workspace";
        /**
         * OperationSpec
         * @description One declared operation, with its own input and output schemas.
         */
        OperationSpec: {
            /**
             * Available
             * @default true
             */
            available: boolean;
            /**
             * Description
             * @default
             */
            description: string;
            /** Id */
            id: string;
            /** @default null */
            input_schema: components["schemas"]["SchemaRef"] | null;
            /** @default null */
            output_schema: components["schemas"]["SchemaRef"] | null;
            /**
             * Requires Capability
             * @default
             */
            requires_capability: string;
            /** @default read_only */
            safety: components["schemas"]["OperationSafety"];
            /** Title */
            title: string;
            /**
             * Unavailable Reason
             * @default
             */
            unavailable_reason: string;
        } & {
            [key: string]: unknown;
        };
        /**
         * OptionChoice
         * @description One value a client can offer, with the reason when this machine cannot use it.
         */
        OptionChoice: {
            /**
             * Available
             * @default true
             */
            available: boolean;
            /** @default stable */
            maturity: components["schemas"]["SupportMaturity"];
            /**
             * Max Processes
             * @default null
             */
            max_processes: number | null;
            /**
             * Title
             * @default
             */
            title: string;
            /**
             * Unavailable Reason
             * @default
             */
            unavailable_reason: string;
            /** Value */
            value: string;
        } & {
            [key: string]: unknown;
        };
        /** ParseRequest */
        ParseRequest: {
            /** Content */
            content: string;
            source: components["schemas"]["DocumentSource"];
        };
        /**
         * ParseResult
         * @description Bytes → envelope, or diagnostics explaining why not.
         */
        ParseResult: {
            /**
             * Diagnostics
             * @default []
             */
            diagnostics: components["schemas"]["Diagnostic"][];
            /** @default null */
            document: components["schemas"]["DocumentEnvelope"] | null;
            /** Ok */
            ok: boolean;
        } & {
            [key: string]: unknown;
        };
        /**
         * PatchBody
         * @description A typed JSON Patch applied to whatever the user already has.
         */
        PatchBody: {
            /**
             * @description discriminator enum property added by openapi-typescript
             * @enum {string}
             */
            kind: "patch";
            patch: components["schemas"]["JsonPatch"];
        } & {
            [key: string]: unknown;
        };
        /**
         * ProviderDescriptor
         * @description Which installed distribution provides an app, and under which contract.
         */
        ProviderDescriptor: {
            /** Distribution */
            distribution: string;
            /** Distribution Version */
            distribution_version: string;
            /**
             * Entry Point Group
             * @default numerixweave.capability_providers
             */
            entry_point_group: string;
            provider_api_version: components["schemas"]["SemanticVersion"];
            /** Provider Id */
            provider_id: string;
            /**
             * Revision
             * @default
             */
            revision: string;
        } & {
            [key: string]: unknown;
        };
        /**
         * ProviderHealth
         * @description Closed vocabulary.
         * @enum {string}
         */
        ProviderHealth: "ok" | "degraded" | "failed";
        /**
         * ProviderProvenance
         * @description Installed distribution metadata that identifies one provider cache entry.
         */
        ProviderProvenance: {
            /** Distribution */
            distribution: string;
            /** Distribution Version */
            distribution_version: string;
            /** Entry Point Group */
            entry_point_group: string;
            /** Entry Point Name */
            entry_point_name: string;
            /** Entry Point Value */
            entry_point_value: string;
        } & {
            [key: string]: unknown;
        };
        /**
         * ProviderState
         * @description Import-light provider discovery state, independent of app readiness.
         * @enum {string}
         */
        ProviderState: "available" | "degraded" | "incompatible" | "failed";
        /**
         * QuestionOption
         * @description One answer to a question of a page, with a one-sentence description.
         */
        QuestionOption: {
            /** Description */
            description: string;
            /** Id */
            id: string;
            /** Label */
            label: string;
        } & {
            [key: string]: unknown;
        };
        /**
         * RecognitionCandidate
         * @description One provider's claim on a set of bytes, with its reasons.
         */
        RecognitionCandidate: {
            /** App Id */
            app_id: string;
            confidence: components["schemas"]["RecognitionConfidence"];
            /** Provider Id */
            provider_id: string;
            /** Reasons */
            reasons: string[];
            /**
             * Schema Id
             * @default
             */
            schema_id: string;
            /** @default null */
            schema_version: components["schemas"]["SemanticVersion"] | null;
            /** Score */
            score: number;
        } & {
            [key: string]: unknown;
        };
        /**
         * RecognitionConfidence
         * @enum {string}
         */
        RecognitionConfidence: "high" | "medium" | "low";
        /** RecognitionRequest */
        RecognitionRequest: {
            /** Content */
            content: string;
            source?: components["schemas"]["DocumentSource"] | null;
        };
        /**
         * RecognitionResult
         * @description Ranked candidates plus an explicit ambiguity rule.
         */
        RecognitionResult: {
            /**
             * Ambiguity Threshold
             * @default 0.15
             */
            ambiguity_threshold: number;
            /**
             * Candidates
             * @default []
             */
            candidates: components["schemas"]["RecognitionCandidate"][];
        } & {
            [key: string]: unknown;
        };
        /**
         * RecoveryHint
         * @description A machine-readable recovery suggestion.
         */
        RecoveryHint: {
            /** Action */
            action: string;
            /**
             * Message
             * @default
             */
            message: string;
        } & {
            [key: string]: unknown;
        };
        /**
         * ReferenceViolation
         * @description An authoring reference that points at something the app never declared.
         */
        ReferenceViolation: {
            /**
             * Fatal
             * @default false
             */
            fatal: boolean;
            /** Kind */
            kind: string;
            /** Message */
            message: string;
            /** Missing Id */
            missing_id: string;
            /** Pointer */
            pointer: string;
        } & {
            [key: string]: unknown;
        };
        /**
         * RemoveOperation
         * @description Remove an existing member. The target must exist.
         */
        RemoveOperation: {
            /**
             * @description discriminator enum property added by openapi-typescript
             * @enum {string}
             */
            op: "remove";
            /** Path */
            path: string;
        } & {
            [key: string]: unknown;
        };
        /** RenderingRequest */
        RenderingRequest: {
            document: components["schemas"]["DocumentEnvelope-Input"];
            format: components["schemas"]["SourceFormat"];
            profile: components["schemas"]["RenderProfile"];
            /**
             * Use Normalized
             * @default false
             */
            use_normalized: boolean;
        };
        /**
         * RenderProfile
         * @description How much of the document a canonical render writes back out.
         * @enum {string}
         */
        RenderProfile: "minimal" | "canonical" | "expanded";
        /**
         * RenderResult
         * @description Provider-rendered document text.
         *
         *     Both ``profile`` and ``provider_revision`` are required: a client that
         *     writes this text to disk must be able to say which profile and which
         *     provider build produced it (D-009 — clients never emit application YAML
         *     from their own templates).
         */
        RenderResult: {
            format: components["schemas"]["SourceFormat"];
            /**
             * Lossless
             * @default true
             */
            lossless: boolean;
            profile: components["schemas"]["RenderProfile"];
            /** Provider Revision */
            provider_revision: string;
            /** Text */
            text: string;
            /**
             * Warnings
             * @default []
             */
            warnings: components["schemas"]["Diagnostic"][];
        } & {
            [key: string]: unknown;
        };
        /**
         * ReplaceOperation
         * @description Replace an existing member. The target must exist.
         */
        ReplaceOperation: {
            /**
             * @description discriminator enum property added by openapi-typescript
             * @enum {string}
             */
            op: "replace";
            /** Path */
            path: string;
            /** Value */
            value: unknown;
        } & {
            [key: string]: unknown;
        };
        /**
         * ResolveArtifactRequest
         * @description One opaque handle previously issued in a run artifact event.
         */
        ResolveArtifactRequest: {
            /** Handle */
            handle: string;
        };
        /**
         * ResolvedArtifactPath
         * @description Contained local file projection consumed only by the native opener.
         */
        ResolvedArtifactPath: {
            /** Path */
            path: string;
        };
        /** ResourceColumn */
        ResourceColumn: {
            /** Key */
            key: string;
            /** Label */
            label: string;
            /**
             * Unit
             * @default
             */
            unit: string;
        } & {
            [key: string]: unknown;
        };
        /**
         * ResourceFact
         * @description One labelled scalar, with units when it is a physical quantity.
         */
        ResourceFact: {
            /** Label */
            label: string;
            /**
             * Pointer
             * @default
             */
            pointer: string;
            /**
             * Unit
             * @default
             */
            unit: string;
            /** Value */
            value: unknown;
        } & {
            [key: string]: unknown;
        };
        /**
         * ResourceHandle
         * @description An opaque reference to something the service can read on the client's behalf.
         */
        ResourceHandle: {
            /**
             * Byte Length
             * @default null
             */
            byte_length: number | null;
            /** Handle */
            handle: string;
            /**
             * Kind
             * @default file
             */
            kind: string;
            /**
             * Label
             * @default
             */
            label: string;
            /**
             * Media Type
             * @default
             */
            media_type: string;
        } & {
            [key: string]: unknown;
        };
        /**
         * ResourceInspection
         * @description The structured answer to "what is in this?".
         */
        ResourceInspection: {
            /**
             * Diagnostics
             * @default []
             */
            diagnostics: components["schemas"]["Diagnostic"][];
            /**
             * Facts
             * @default []
             */
            facts: components["schemas"]["ResourceFact"][];
            /** @default null */
            preview: components["schemas"]["ResourcePreview"] | null;
            /**
             * References
             * @default []
             */
            references: components["schemas"]["ResourceReference"][];
            resource: components["schemas"]["ResourceHandle"];
            /**
             * Tables
             * @default []
             */
            tables: components["schemas"]["ResourceTable"][];
        } & {
            [key: string]: unknown;
        };
        /**
         * ResourceLimits
         * @description Bounds the service enforces. Every field optional; none of them a promise.
         */
        ResourceLimits: {
            /**
             * Cpu Count
             * @default null
             */
            cpu_count: number | null;
            /**
             * Max Output Bytes
             * @default null
             */
            max_output_bytes: number | null;
            /**
             * Memory Bytes
             * @default null
             */
            memory_bytes: number | null;
            /**
             * Terminate Grace Seconds
             * @default null
             */
            terminate_grace_seconds: number | null;
            /**
             * Wall Time Seconds
             * @default null
             */
            wall_time_seconds: number | null;
        } & {
            [key: string]: unknown;
        };
        /**
         * ResourcePreview
         * @description A cheap look at a resource — always a handle, never inline bytes.
         */
        ResourcePreview: {
            handle: components["schemas"]["ResourceHandle"];
            /** Kind */
            kind: string;
            /**
             * Note
             * @default
             */
            note: string;
        } & {
            [key: string]: unknown;
        };
        /**
         * ResourceReference
         * @description A pointer to somewhere else: another resource, or a place in the document.
         */
        ResourceReference: {
            /** @default null */
            handle: components["schemas"]["ResourceHandle"] | null;
            /**
             * Note
             * @default
             */
            note: string;
            /**
             * Pointer
             * @default
             */
            pointer: string;
            /** Title */
            title: string;
        } & {
            [key: string]: unknown;
        };
        /**
         * ResourceTable
         * @description A small table. Rows are positional against ``columns``.
         */
        ResourceTable: {
            /** Columns */
            columns: components["schemas"]["ResourceColumn"][];
            /**
             * Rows
             * @default []
             */
            rows: unknown[][];
            /** Title */
            title: string;
        } & {
            [key: string]: unknown;
        };
        /**
         * RunArtifact
         * @description Something the run produced, referenced by handle.
         */
        RunArtifact: {
            /**
             * Declared
             * @default true
             */
            declared: boolean;
            handle: components["schemas"]["ResourceHandle"];
            /** Name */
            name: string;
        } & {
            [key: string]: unknown;
        };
        /**
         * RunEvent
         * @description One event in an ordered run stream.
         */
        RunEvent: {
            /** @default null */
            artifact: components["schemas"]["RunArtifact"] | null;
            /** Details */
            details?: {
                [key: string]: unknown;
            };
            /** @default null */
            diagnostic: components["schemas"]["Diagnostic"] | null;
            /** @default null */
            error: components["schemas"]["ErrorEnvelope"] | null;
            /**
             * Exit Code
             * @default null
             */
            exit_code: number | null;
            /** Kind */
            kind: string;
            /** @default null */
            log: components["schemas"]["RunLog"] | null;
            /** @default null */
            progress: components["schemas"]["RunProgress"] | null;
            /**
             * Reason
             * @default
             */
            reason: string;
            /** Run Id */
            run_id: string;
            /** Sequence */
            sequence: number;
            /**
             * Timestamp
             * @default null
             */
            timestamp: string | null;
            version: components["schemas"]["SemanticVersion"];
        } & {
            [key: string]: unknown;
        };
        /**
         * RunLog
         * @description One chunk of output, attributed to a stream.
         */
        RunLog: {
            /**
             * Rank
             * @default null
             */
            rank: number | null;
            stream: components["schemas"]["LogStream"];
            /** Text */
            text: string;
        } & {
            [key: string]: unknown;
        };
        /**
         * RunOptions
         * @description The choices of one start. An app narrows them in a subclass.
         *
         *     Unknown keys are refused, unlike in the other contract models: an option that is silently
         *     ignored would start another run than the one that was asked for.
         */
        RunOptions: {
            /**
             * Backend
             * @description Where the kernels run. Without a value the service's TI_BACKEND decides, and cpu when that is not set.
             * @default null
             */
            backend: ("cpu" | "cuda" | "vulkan" | "metal") | null;
            /**
             * GPUs
             * @description GPU numbers, one per process, counted among the GPUs the service sees. Without a value the first ones are used.
             * @default null
             */
            devices: number[] | null;
            /**
             * Launcher
             * @description Program that starts the processes. Without a value: none for one process, loopback on cpu, torchrun on cuda.
             * @default null
             */
            launcher: ("none" | "loopback" | "torchrun") | null;
            /**
             * Processes
             * @description Number of processes. Several processes split the domain and need a decomposition in the document.
             * @default 1
             */
            processes: number;
        };
        /**
         * RunOptionsDescriptor
         * @description The run options of one app on this machine.
         */
        RunOptionsDescriptor: {
            /** App Id */
            app_id: string;
            /**
             * Backends
             * @default []
             */
            backends: components["schemas"]["OptionChoice"][];
            /**
             * @default {
             *       "backend": null,
             *       "devices": null,
             *       "launcher": null,
             *       "processes": 1
             *     }
             */
            defaults: components["schemas"]["RunOptions"];
            /**
             * Launchers
             * @default []
             */
            launchers: components["schemas"]["OptionChoice"][];
            /** @default null */
            machine: components["schemas"]["MachineFacts"] | null;
            /** Options Schema */
            options_schema?: {
                [key: string]: unknown;
            };
            /** Supported */
            supported: boolean;
            /**
             * Unsupported Reason
             * @default
             */
            unsupported_reason: string;
        } & {
            [key: string]: unknown;
        };
        /**
         * RunProgress
         * @description Where a run has got to. ``fraction`` is 0..1 when it is knowable at all.
         */
        RunProgress: {
            /**
             * Fraction
             * @default null
             */
            fraction: number | null;
            /**
             * Message
             * @default
             */
            message: string;
            /**
             * Stage
             * @default
             */
            stage: string;
            /**
             * Step
             * @default null
             */
            step: number | null;
            /**
             * Total Steps
             * @default null
             */
            total_steps: number | null;
        } & {
            [key: string]: unknown;
        };
        /**
         * RunSpec
         * @description Everything needed to start a run, as structured data (D-010).
         *
         *     There is no shell anywhere in this object: ``argv`` is a list, the
         *     environment is a list of name/value pairs, staging is declarative, and the
         *     keys a shell string would arrive under are rejected outright.
         */
        RunSpec: {
            /** Argv */
            argv: string[];
            /**
             * Artifacts
             * @default []
             */
            artifacts: components["schemas"]["ArtifactDeclaration"][];
            /**
             * Cwd
             * @default
             */
            cwd: string;
            /**
             * Env
             * @default []
             */
            env: components["schemas"]["EnvEntry"][];
            /**
             * Env Passthrough
             * @default []
             */
            env_passthrough: string[];
            /**
             * Lifeline
             * @default false
             */
            lifeline: boolean;
            /**
             * @default {
             *       "cpu_count": null,
             *       "max_output_bytes": null,
             *       "memory_bytes": null,
             *       "terminate_grace_seconds": null,
             *       "wall_time_seconds": null
             *     }
             */
            limits: components["schemas"]["ResourceLimits"];
            /**
             * Staging
             * @default []
             */
            staging: components["schemas"]["StagingEntry"][];
        } & {
            [key: string]: unknown;
        };
        /**
         * RunStatus
         * @description Connection-independent snapshot returned by start, status, and cancel.
         */
        RunStatus: {
            /** Active */
            active: boolean;
            /**
             * Created At
             * Format: date-time
             */
            created_at: string;
            /** Event Count */
            event_count: number;
            /** Exit Code */
            exit_code?: number | null;
            /** Finished At */
            finished_at?: string | null;
            /** Pid */
            pid?: number | null;
            /** Run Id */
            run_id: string;
            /** Started At */
            started_at?: string | null;
            /** State */
            state: string;
            /**
             * Terminal Kind
             * @default
             */
            terminal_kind: string;
        };
        /**
         * SchemaBundle
         * @description One self-contained JSON Schema 2020-12 document plus its revision metadata.
         */
        SchemaBundle: {
            /**
             * Dialect
             * @default https://json-schema.org/draft/2020-12/schema
             */
            dialect: string;
            /**
             * Revision
             * @default
             */
            revision: string;
            /** Root */
            root: {
                [key: string]: unknown;
            };
            /** Schema Id */
            schema_id: string;
            version: components["schemas"]["SemanticVersion"];
        } & {
            [key: string]: unknown;
        };
        /**
         * SchemaRef
         * @description A pointer to one schema bundle, by id, revision, and document-schema version.
         */
        SchemaRef: {
            /**
             * Revision
             * @default
             */
            revision: string;
            /** Schema Id */
            schema_id: string;
            version: components["schemas"]["SemanticVersion"];
        } & {
            [key: string]: unknown;
        };
        /**
         * SemanticVersion
         * @description A three-part semantic version. Domains never share this object.
         */
        SemanticVersion: {
            /** Major */
            major: number;
            /** Minor */
            minor: number;
            /**
             * Patch
             * @default 0
             */
            patch: number;
        } & {
            [key: string]: unknown;
        };
        /**
         * Severity
         * @description Closed vocabulary: a client must handle every member, so adding one is a major.
         * @enum {string}
         */
        Severity: "error" | "warning" | "info" | "hint";
        /**
         * SourceFormat
         * @description Document formats. An application takes only those in its ``document_formats``.
         * @enum {string}
         */
        SourceFormat: "yaml" | "json";
        /**
         * SourceSpan
         * @description 1-based line/column span in the *authored* source text.
         */
        SourceSpan: {
            /** End Column */
            end_column: number;
            /** End Line */
            end_line: number;
            /** Start Column */
            start_column: number;
            /** Start Line */
            start_line: number;
        } & {
            [key: string]: unknown;
        };
        /**
         * StagingAction
         * @description What the service does to prepare the run directory. Closed vocabulary.
         * @enum {string}
         */
        StagingAction: "copy" | "write" | "mkdir";
        /**
         * StagingEntry
         * @description One file or directory prepared inside the run directory.
         */
        StagingEntry: {
            action: components["schemas"]["StagingAction"];
            /**
             * Content
             * @default
             */
            content: string;
            /**
             * Source
             * @default
             */
            source: string;
            /** Target */
            target: string;
        } & {
            [key: string]: unknown;
        };
        /** StartRunRequest */
        StartRunRequest: {
            /** App Id */
            app_id: string;
            document: components["schemas"]["DocumentEnvelope-Input"];
            options?: components["schemas"]["RunOptions"] | null;
        };
        /**
         * SuggestedFix
         * @description A machine-applicable, independently reviewable fix.
         *
         *     ``patch`` always targets the **authored** document — normalization is a
         *     provider output, never the client's editable source of truth.
         */
        SuggestedFix: {
            /**
             * Description
             * @default
             */
            description: string;
            patch: components["schemas"]["JsonPatch"];
            /**
             * Safe
             * @default true
             */
            safe: boolean;
            /** Title */
            title: string;
        } & {
            [key: string]: unknown;
        };
        /**
         * SupportMaturity
         * @description How settled a capability's contract is. Closed vocabulary.
         * @enum {string}
         */
        SupportMaturity: "experimental" | "beta" | "stable" | "deprecated";
        /**
         * SupportState
         * @description Runtime support for one option in one document (D-007).
         *
         *     Distinct from :class:`~nw_capabilities.contracts.capabilities.SupportMaturity`,
         *     which describes a capability across all documents.
         * @enum {string}
         */
        SupportState: "supported" | "experimental" | "unavailable" | "unsupported";
        /**
         * SystemMetadataResponse
         * @description Authenticated, client-neutral service metadata.
         */
        SystemMetadataResponse: {
            /**
             * Allowed Roots
             * @default []
             */
            allowed_roots: string[];
            /** Auth Header */
            auth_header: string;
            /**
             * Openapi Path
             * @default /api/openapi.json
             */
            openapi_path: string;
            /**
             * @default {
             *       "major": 1,
             *       "minor": 4,
             *       "patch": 0
             *     }
             */
            protocol_version: components["schemas"]["SemanticVersion"];
            /**
             * Service
             * @default NumerixWeave capability service
             */
            service: string;
            /** Service Version */
            service_version: string;
        };
        /**
         * Template
         * @description A named starting point for a document.
         */
        Template: {
            applies_to: components["schemas"]["CompatibilityPredicate"];
            /** Body */
            body: components["schemas"]["DocumentBody"] | components["schemas"]["PatchBody"];
            /**
             * Description
             * @default
             */
            description: string;
            /** Diagnostics */
            diagnostics: string[];
            /**
             * Evidence
             * @default []
             */
            evidence: components["schemas"]["EvidenceRef"][];
            /** Id */
            id: string;
            /** Runnable */
            runnable: boolean;
            /** Title */
            title: string;
            validation_status: components["schemas"]["TemplateValidationStatus"];
        } & {
            [key: string]: unknown;
        };
        /**
         * TemplateValidationStatus
         * @description Provider-owned validation result for a template document.
         * @enum {string}
         */
        TemplateValidationStatus: "valid" | "broken" | "scaffolded";
        /**
         * TestOperation
         * @description Assert a value. Guards a suggested fix against a document that moved on.
         */
        TestOperation: {
            /**
             * @description discriminator enum property added by openapi-typescript
             * @enum {string}
             */
            op: "test";
            /** Path */
            path: string;
            /** Value */
            value: unknown;
        } & {
            [key: string]: unknown;
        };
        /**
         * UiStateRef
         * @description Resolved support state for one location in one document (D-007).
         *
         *     Anything other than ``supported`` needs a user-facing reason — the same rule
         *     the capability contract applies to unavailable capabilities.
         */
        UiStateRef: {
            /**
             * Enabled
             * @default true
             */
            enabled: boolean;
            /** Pointer */
            pointer: string;
            /**
             * Reason
             * @default
             */
            reason: string;
            state: components["schemas"]["SupportState"];
            /**
             * Visible
             * @default true
             */
            visible: boolean;
        } & {
            [key: string]: unknown;
        };
        /** ValidationError */
        ValidationError: {
            /** Context */
            ctx?: Record<string, never>;
            /** Input */
            input?: unknown;
            /** Location */
            loc: (string | number)[];
            /** Message */
            msg: string;
            /** Error Type */
            type: string;
        };
        /**
         * VersionDomain
         * @description The six independently versioned domains. Never one coupled number.
         * @enum {string}
         */
        VersionDomain: "protocol" | "provider" | "document-schema" | "authoring-profile" | "run-event" | "widget";
        /**
         * WidgetRef
         * @description ``name@major`` plus its fallback policy. Never a payload.
         */
        WidgetRef: {
            /** @default optional */
            fallback: components["schemas"]["FallbackPolicy"];
            /** Major */
            major: number;
            /** Name */
            name: string;
        } & {
            [key: string]: unknown;
        };
        /**
         * Workflow
         * @description An ordered set of steps, optionally seeding a document.
         *
         *     ``seed`` starts a new document. ``identity`` and ``starting_values`` turn a document that
         *     already has content into this workflow; :func:`apply_workflow_seed` is the reference for
         *     how a client applies them.
         */
        Workflow: {
            /** Answers */
            answers?: {
                [key: string]: string[];
            };
            /**
             * @default {
             *       "app_id": "",
             *       "required_capabilities": [],
             *       "schema_version": null
             *     }
             */
            applies_to: components["schemas"]["CompatibilityPredicate"];
            /**
             * Description
             * @default
             */
            description: string;
            /**
             * Evidence
             * @default []
             */
            evidence: components["schemas"]["EvidenceRef"][];
            /** Id */
            id: string;
            identity?: components["schemas"]["JsonPatch"];
            /**
             * Seed
             * @default null
             */
            seed: (components["schemas"]["DocumentBody"] | components["schemas"]["PatchBody"]) | null;
            starting_values?: components["schemas"]["JsonPatch"];
            /** Steps */
            steps: components["schemas"]["WorkflowStep"][];
            /** Title */
            title: string;
        } & {
            [key: string]: unknown;
        };
        /**
         * WorkflowStep
         * @description One step of a guided workflow. Points at existing surface; adds no new UI.
         */
        WorkflowStep: {
            /**
             * Action Id
             * @default
             */
            action_id: string;
            /**
             * Completion
             * @default []
             */
            completion: components["schemas"]["CompletionHint"][];
            /**
             * Description
             * @default
             */
            description: string;
            /** Id */
            id: string;
            /**
             * Operation Id
             * @default
             */
            operation_id: string;
            /** Title */
            title: string;
            /**
             * View Id
             * @default
             */
            view_id: string;
        } & {
            [key: string]: unknown;
        };
    };
    responses: never;
    parameters: never;
    requestBodies: never;
    headers: never;
    pathItems: never;
}
export type ActionRef = components['schemas']['ActionRef'];
export type AddOperation = components['schemas']['AddOperation'];
export type AppInventory = components['schemas']['AppInventory'];
export type AppManifest = components['schemas']['AppManifest'];
export type AppStatus = components['schemas']['AppStatus'];
export type ArtifactDeclaration = components['schemas']['ArtifactDeclaration'];
export type AuthoringBlock = components['schemas']['AuthoringBlock'];
export type AuthoringField = components['schemas']['AuthoringField'];
export type AuthoringPage = components['schemas']['AuthoringPage'];
export type AuthoringProfile = components['schemas']['AuthoringProfile'];
export type AuthoringQuestion = components['schemas']['AuthoringQuestion'];
export type AuthoringView = components['schemas']['AuthoringView'];
export type CapabilitySpec = components['schemas']['CapabilitySpec'];
export type CaseCheck = components['schemas']['CaseCheck'];
export type CaseFinding = components['schemas']['CaseFinding'];
export type CaseInput = components['schemas']['CaseInput'];
export type Catalog = components['schemas']['Catalog'];
export type CatalogEntry = components['schemas']['CatalogEntry'];
export type CheckRequest = components['schemas']['CheckRequest'];
export type Comparison = components['schemas']['Comparison'];
export type CompatibilityPredicate = components['schemas']['CompatibilityPredicate'];
export type CompatibilityRange = components['schemas']['CompatibilityRange'];
export type CompletionHint = components['schemas']['CompletionHint'];
export type ConditionGroup = components['schemas']['ConditionGroup'];
export type ConditionNot = components['schemas']['ConditionNot'];
export type Diagnostic = components['schemas']['Diagnostic'];
export type DiagnosticSource = components['schemas']['DiagnosticSource'];
export type DocumentBody = components['schemas']['DocumentBody'];
export type DocumentEnvelope = components['schemas']['DocumentEnvelope'];
export type DocumentEnvelopeInput = components['schemas']['DocumentEnvelope-Input'];
export type DocumentEnvelopeOutput = components['schemas']['DocumentEnvelope-Output'];
export type DocumentRequest = components['schemas']['DocumentRequest'];
export type DocumentSource = components['schemas']['DocumentSource'];
export type DomainVersions = components['schemas']['DomainVersions'];
export type EnvEntry = components['schemas']['EnvEntry'];
export type ErrorEnvelope = components['schemas']['ErrorEnvelope'];
export type EvaluationResult = components['schemas']['EvaluationResult'];
export type EvidenceKind = components['schemas']['EvidenceKind'];
export type EvidenceRef = components['schemas']['EvidenceRef'];
export type ExposureLevel = components['schemas']['ExposureLevel'];
export type FallbackPolicy = components['schemas']['FallbackPolicy'];
export type FindingLevel = components['schemas']['FindingLevel'];
export type HealthResponse = components['schemas']['HealthResponse'];
export type HttpValidationError = components['schemas']['HTTPValidationError'];
export type InstalledApp = components['schemas']['InstalledApp'];
export type JsonPatch = components['schemas']['JsonPatch'];
export type LogStream = components['schemas']['LogStream'];
export type MachineFacts = components['schemas']['MachineFacts'];
export type MigrationOutcome = components['schemas']['MigrationOutcome'];
export type MigrationRequest = components['schemas']['MigrationRequest'];
export type MigrationResult = components['schemas']['MigrationResult'];
export type OperationInvocationBody = components['schemas']['OperationInvocationBody'];
export type OperationRequest = components['schemas']['OperationRequest'];
export type OperationResult = components['schemas']['OperationResult'];
export type OperationSafety = components['schemas']['OperationSafety'];
export type OperationSpec = components['schemas']['OperationSpec'];
export type OptionChoice = components['schemas']['OptionChoice'];
export type ParseRequest = components['schemas']['ParseRequest'];
export type ParseResult = components['schemas']['ParseResult'];
export type PatchBody = components['schemas']['PatchBody'];
export type ProviderDescriptor = components['schemas']['ProviderDescriptor'];
export type ProviderHealth = components['schemas']['ProviderHealth'];
export type ProviderProvenance = components['schemas']['ProviderProvenance'];
export type ProviderState = components['schemas']['ProviderState'];
export type QuestionOption = components['schemas']['QuestionOption'];
export type RecognitionCandidate = components['schemas']['RecognitionCandidate'];
export type RecognitionConfidence = components['schemas']['RecognitionConfidence'];
export type RecognitionRequest = components['schemas']['RecognitionRequest'];
export type RecognitionResult = components['schemas']['RecognitionResult'];
export type RecoveryHint = components['schemas']['RecoveryHint'];
export type ReferenceViolation = components['schemas']['ReferenceViolation'];
export type RemoveOperation = components['schemas']['RemoveOperation'];
export type RenderingRequest = components['schemas']['RenderingRequest'];
export type RenderProfile = components['schemas']['RenderProfile'];
export type RenderResult = components['schemas']['RenderResult'];
export type ReplaceOperation = components['schemas']['ReplaceOperation'];
export type ResolveArtifactRequest = components['schemas']['ResolveArtifactRequest'];
export type ResolvedArtifactPath = components['schemas']['ResolvedArtifactPath'];
export type ResourceColumn = components['schemas']['ResourceColumn'];
export type ResourceFact = components['schemas']['ResourceFact'];
export type ResourceHandle = components['schemas']['ResourceHandle'];
export type ResourceInspection = components['schemas']['ResourceInspection'];
export type ResourceLimits = components['schemas']['ResourceLimits'];
export type ResourcePreview = components['schemas']['ResourcePreview'];
export type ResourceReference = components['schemas']['ResourceReference'];
export type ResourceTable = components['schemas']['ResourceTable'];
export type RunArtifact = components['schemas']['RunArtifact'];
export type RunEvent = components['schemas']['RunEvent'];
export type RunLog = components['schemas']['RunLog'];
export type RunOptions = components['schemas']['RunOptions'];
export type RunOptionsDescriptor = components['schemas']['RunOptionsDescriptor'];
export type RunProgress = components['schemas']['RunProgress'];
export type RunSpec = components['schemas']['RunSpec'];
export type RunStatus = components['schemas']['RunStatus'];
export type SchemaBundle = components['schemas']['SchemaBundle'];
export type SchemaRef = components['schemas']['SchemaRef'];
export type SemanticVersion = components['schemas']['SemanticVersion'];
export type Severity = components['schemas']['Severity'];
export type SourceFormat = components['schemas']['SourceFormat'];
export type SourceSpan = components['schemas']['SourceSpan'];
export type StagingAction = components['schemas']['StagingAction'];
export type StagingEntry = components['schemas']['StagingEntry'];
export type StartRunRequest = components['schemas']['StartRunRequest'];
export type SuggestedFix = components['schemas']['SuggestedFix'];
export type SupportMaturity = components['schemas']['SupportMaturity'];
export type SupportState = components['schemas']['SupportState'];
export type SystemMetadataResponse = components['schemas']['SystemMetadataResponse'];
export type Template = components['schemas']['Template'];
export type TemplateValidationStatus = components['schemas']['TemplateValidationStatus'];
export type TestOperation = components['schemas']['TestOperation'];
export type UiStateRef = components['schemas']['UiStateRef'];
export type ValidationError = components['schemas']['ValidationError'];
export type VersionDomain = components['schemas']['VersionDomain'];
export type WidgetRef = components['schemas']['WidgetRef'];
export type Workflow = components['schemas']['Workflow'];
export type WorkflowStep = components['schemas']['WorkflowStep'];
export type $defs = Record<string, never>;
export interface operations {
    listCapabilityProviders: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Successful Response */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AppInventory"];
                };
            };
            /** @description Missing or invalid capability-service authentication token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Conflict */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
        };
    };
    getCapabilityProviderCatalogs: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                app_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Successful Response */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Catalog"][];
                };
            };
            /** @description Missing or invalid capability-service authentication token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Not Found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Conflict */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Validation Error */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["HTTPValidationError"];
                };
            };
            /** @description Service Unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Gateway Timeout */
            504: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
        };
    };
    checkDocument: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                app_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CheckRequest"];
            };
        };
        responses: {
            /** @description Successful Response */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CaseCheck"];
                };
            };
            /** @description Missing or invalid capability-service authentication token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Not Found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Conflict */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Content Too Large */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Unprocessable Content */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Bad Gateway */
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Service Unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Gateway Timeout */
            504: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
        };
    };
    evaluateDocument: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                app_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["DocumentRequest"];
            };
        };
        responses: {
            /** @description Successful Response */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EvaluationResult"];
                };
            };
            /** @description Missing or invalid capability-service authentication token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Not Found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Conflict */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Content Too Large */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Unprocessable Content */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Bad Gateway */
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Service Unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Gateway Timeout */
            504: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
        };
    };
    migrateDocument: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                app_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["MigrationRequest"];
            };
        };
        responses: {
            /** @description Successful Response */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MigrationResult"];
                };
            };
            /** @description Missing or invalid capability-service authentication token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Not Found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Conflict */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Content Too Large */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Unprocessable Content */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Bad Gateway */
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Service Unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Gateway Timeout */
            504: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
        };
    };
    normalizeDocument: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                app_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["DocumentRequest"];
            };
        };
        responses: {
            /** @description Successful Response */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DocumentEnvelope-Output"];
                };
            };
            /** @description Missing or invalid capability-service authentication token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Not Found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Conflict */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Content Too Large */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Unprocessable Content */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Bad Gateway */
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Service Unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Gateway Timeout */
            504: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
        };
    };
    parseDocument: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                app_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ParseRequest"];
            };
        };
        responses: {
            /** @description Successful Response */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ParseResult"];
                };
            };
            /** @description Missing or invalid capability-service authentication token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Not Found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Conflict */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Content Too Large */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Unprocessable Content */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Bad Gateway */
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Service Unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Gateway Timeout */
            504: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
        };
    };
    renderDocument: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                app_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["RenderingRequest"];
            };
        };
        responses: {
            /** @description Successful Response */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RenderResult"];
                };
            };
            /** @description Missing or invalid capability-service authentication token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Not Found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Conflict */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Content Too Large */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Unprocessable Content */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Bad Gateway */
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Service Unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Gateway Timeout */
            504: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
        };
    };
    getCapabilityProviderManifest: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                app_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Successful Response */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AppManifest"];
                };
            };
            /** @description Missing or invalid capability-service authentication token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Not Found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Conflict */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Validation Error */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["HTTPValidationError"];
                };
            };
            /** @description Service Unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Gateway Timeout */
            504: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
        };
    };
    listOperations: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                app_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Successful Response */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["OperationSpec"][];
                };
            };
            /** @description Missing or invalid capability-service authentication token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Not Found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Conflict */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Content Too Large */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Unprocessable Content */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Bad Gateway */
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Service Unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Gateway Timeout */
            504: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
        };
    };
    invokeOperation: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                app_id: string;
                operation_id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["OperationInvocationBody"];
            };
        };
        responses: {
            /** @description Successful Response */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["OperationResult"];
                };
            };
            /** @description Missing or invalid capability-service authentication token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Not Found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Conflict */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Content Too Large */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Unprocessable Content */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Bad Gateway */
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Service Unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Gateway Timeout */
            504: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
        };
    };
    getCapabilityProviderPresentation: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                app_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Successful Response */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AuthoringProfile"];
                };
            };
            /** @description Missing or invalid capability-service authentication token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Not Found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Conflict */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Validation Error */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["HTTPValidationError"];
                };
            };
            /** @description Service Unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Gateway Timeout */
            504: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
        };
    };
    getCapabilityProviderRunOptions: {
        parameters: {
            query?: {
                refresh?: boolean;
            };
            header?: never;
            path: {
                app_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Successful Response */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RunOptionsDescriptor"];
                };
            };
            /** @description Missing or invalid capability-service authentication token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Not Found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Conflict */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Validation Error */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["HTTPValidationError"];
                };
            };
            /** @description Bad Gateway */
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Service Unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
        };
    };
    getCapabilityProviderSchemas: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                app_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Successful Response */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SchemaBundle"][];
                };
            };
            /** @description Missing or invalid capability-service authentication token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Not Found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Conflict */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Validation Error */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["HTTPValidationError"];
                };
            };
            /** @description Service Unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Gateway Timeout */
            504: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
        };
    };
    getCapabilityProviderTemplates: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                app_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Successful Response */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Template"][];
                };
            };
            /** @description Missing or invalid capability-service authentication token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Not Found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Conflict */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Validation Error */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["HTTPValidationError"];
                };
            };
            /** @description Service Unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Gateway Timeout */
            504: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
        };
    };
    getCapabilityProviderWorkflows: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                app_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Successful Response */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Workflow"][];
                };
            };
            /** @description Missing or invalid capability-service authentication token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Not Found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Conflict */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Validation Error */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["HTTPValidationError"];
                };
            };
            /** @description Service Unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Gateway Timeout */
            504: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
        };
    };
    recognizeDocument: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["RecognitionRequest"];
            };
        };
        responses: {
            /** @description Successful Response */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RecognitionResult"];
                };
            };
            /** @description Missing or invalid capability-service authentication token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Not Found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Conflict */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Content Too Large */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Unprocessable Content */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Bad Gateway */
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Service Unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Gateway Timeout */
            504: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
        };
    };
    getCapabilityServiceHealth: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Successful Response */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["HealthResponse"];
                };
            };
        };
    };
    startCapabilityRun: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["StartRunRequest"];
            };
        };
        responses: {
            /** @description Successful Response */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RunStatus"];
                };
            };
            /** @description Missing or invalid capability-service authentication token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Not Found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Conflict */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Content Too Large */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Unprocessable Content */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Bad Gateway */
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Service Unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Gateway Timeout */
            504: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
        };
    };
    getCapabilityRunStatus: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                run_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Successful Response */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RunStatus"];
                };
            };
            /** @description Missing or invalid capability-service authentication token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Not Found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Validation Error */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["HTTPValidationError"];
                };
            };
        };
    };
    cancelCapabilityRun: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                run_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Successful Response */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RunStatus"];
                };
            };
            /** @description Missing or invalid capability-service authentication token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Not Found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Validation Error */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["HTTPValidationError"];
                };
            };
        };
    };
    streamCapabilityRunEvents: {
        parameters: {
            query?: {
                after?: number;
            };
            header?: never;
            path: {
                run_id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Successful Response */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": unknown;
                };
            };
            /** @description Missing or invalid capability-service authentication token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Not Found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Validation Error */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["HTTPValidationError"];
                };
            };
        };
    };
    resolveCapabilityRunArtifact: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ResolveArtifactRequest"];
            };
        };
        responses: {
            /** @description Successful Response */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ResolvedArtifactPath"];
                };
            };
            /** @description Missing or invalid capability-service authentication token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Not Found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Conflict */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
            /** @description Validation Error */
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["HTTPValidationError"];
                };
            };
        };
    };
    getCapabilityServiceMetadata: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Successful Response */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SystemMetadataResponse"];
                };
            };
            /** @description Missing or invalid capability-service authentication token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorEnvelope"];
                };
            };
        };
    };
}
