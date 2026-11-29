/**
 * Provider-owned open/save lifecycle.
 *
 * Open: native dialog → recognize → resolve ambiguity → parse → evaluate → store.
 * Save: native dialog → provider render → write RenderResult.text.
 * TypeScript never serializes application YAML.
 */

import { capabilityRequest } from "./capability_client.ts";
import type { AppId } from "./app_catalog.ts";
import {
  bestCandidate,
  isAmbiguous,
  isRecognized,
} from "./app_detection.ts";
import type {
  EvaluationResult,
  ParseResult,
  RecognitionCandidate,
  RecognitionResult,
  RenderResult,
} from "./api.generated.ts";
import {
  documentFromEnvelope,
  reduceDocument,
  sourceFormatFromPath,
  toDocumentEnvelopeInput,
  utf8Length,
  type SimulationDocument,
} from "./document_store.ts";
import { displayNameFromPath } from "./path_privacy.ts";
import { openYamlDialog, readTextFile, saveYamlDialog, writeTextFile } from "../tauri.ts";

export interface ProtocolTransport {
  request<T>(path: string, body?: unknown): Promise<T>;
}

export interface DocumentFileIo {
  pickOpenPath(): Promise<string | null>;
  pickSavePath(defaultName: string): Promise<string | null>;
  readText(path: string): Promise<string>;
  writeText(path: string, text: string): Promise<void>;
}

export interface AmbiguityChooser {
  chooseApp(candidates: RecognitionCandidate[], result: RecognitionResult): Promise<AppId | null>;
}

export interface DocumentControllerOptions {
  transport?: ProtocolTransport;
  io?: DocumentFileIo;
  chooser?: AmbiguityChooser;
}

export type OpenDocumentFailure =
  | { ok: false; reason: "cancelled" | "unrecognized" | "ambiguous-cancelled" | "parse-failed" | "error"; message: string };

export type OpenDocumentSuccess = { ok: true; document: SimulationDocument };

export type OpenDocumentResult = OpenDocumentSuccess | OpenDocumentFailure;

export type SaveDocumentResult =
  | { ok: true; path: string; text: string; document: SimulationDocument }
  | { ok: false; reason: "cancelled" | "no-document" | "error"; message: string };

export function defaultProtocolTransport(): ProtocolTransport {
  return {
    request<T>(path: string, body?: unknown): Promise<T> {
      return capabilityRequest<T>(path, body);
    },
  };
}

export function defaultDocumentFileIo(): DocumentFileIo {
  return {
    pickOpenPath: () => openYamlDialog(),
    pickSavePath: (defaultName) => saveYamlDialog(defaultName),
    readText: (path) => readTextFile(path),
    writeText: (path, contents) => writeTextFile(path, contents),
  };
}

export async function openDocument(
  options: DocumentControllerOptions = {}
): Promise<OpenDocumentResult> {
  const transport = options.transport ?? defaultProtocolTransport();
  const io = options.io ?? defaultDocumentFileIo();
  const chooser = options.chooser;

  const path = await io.pickOpenPath();
  if (!path) return { ok: false, reason: "cancelled", message: "open cancelled" };

  let content: string;
  try {
    content = await io.readText(path);
  } catch (err) {
    return { ok: false, reason: "error", message: String(err) };
  }

  const source = {
    format: sourceFormatFromPath(path),
    // Native picker paths are local Studio state. Capability providers receive
    // content plus a non-absolute display name so the service path boundary
    // cannot reject a file the user explicitly selected.
    path: displayNameFromPath(path),
    byte_length: utf8Length(content),
    sha256: "",
  };

  let recognition: RecognitionResult;
  try {
    recognition = await transport.request<RecognitionResult>("/api/documents/recognize", {
      content,
      source,
    });
  } catch (err) {
    return { ok: false, reason: "error", message: String(err) };
  }

  if (!isRecognized(recognition)) {
    return {
      ok: false,
      reason: "unrecognized",
      message: "no application recognized this document",
    };
  }

  let appId: AppId | null = null;
  if (isAmbiguous(recognition)) {
    if (!chooser) {
      return {
        ok: false,
        reason: "ambiguous-cancelled",
        message: "document matches multiple applications; choose one to continue",
      };
    }
    appId = await chooser.chooseApp(recognition.candidates ?? [], recognition);
    if (!appId) {
      return { ok: false, reason: "ambiguous-cancelled", message: "application choice cancelled" };
    }
  } else {
    appId = bestCandidate(recognition)?.app_id ?? null;
  }

  if (!appId) {
    return {
      ok: false,
      reason: "unrecognized",
      message: "no application recognized this document",
    };
  }

  let parsed: ParseResult;
  try {
    parsed = await transport.request<ParseResult>(
      `/api/apps/${encodeURIComponent(appId)}/documents/parse`,
      { content, source }
    );
  } catch (err) {
    return { ok: false, reason: "error", message: String(err) };
  }

  if (!parsed.ok || parsed.document == null) {
    return { ok: false, reason: "parse-failed", message: "provider could not parse the document" };
  }

  let document = documentFromEnvelope(parsed.document, {
    sourcePath: path,
    dirty: false,
  });

  try {
    const evaluation = await transport.request<EvaluationResult>(
      `/api/apps/${encodeURIComponent(appId)}/documents/evaluate`,
      { document: toDocumentEnvelopeInput(document) }
    );
    document = reduceDocument(document, { type: "evaluate", result: evaluation });
  } catch (err) {
    return { ok: false, reason: "error", message: String(err) };
  }

  return { ok: true, document };
}

export async function saveDocument(
  document: SimulationDocument,
  options: DocumentControllerOptions = {}
): Promise<SaveDocumentResult> {
  if (!document.appId) {
    return { ok: false, reason: "no-document", message: "no application is associated with this document" };
  }

  const transport = options.transport ?? defaultProtocolTransport();
  const io = options.io ?? defaultDocumentFileIo();
  const defaultName = saveDefaultName(document);
  const path = await io.pickSavePath(defaultName);
  if (!path) return { ok: false, reason: "cancelled", message: "save cancelled" };

  let rendered: RenderResult;
  try {
    rendered = await transport.request<RenderResult>(
      `/api/apps/${encodeURIComponent(document.appId)}/documents/render`,
      {
        document: toDocumentEnvelopeInput(document),
        format: sourceFormatFromPath(path),
        profile: "canonical",
        use_normalized: false,
      }
    );
  } catch (err) {
    return { ok: false, reason: "error", message: String(err) };
  }

  try {
    await io.writeText(path, rendered.text);
  } catch (err) {
    return { ok: false, reason: "error", message: String(err) };
  }

  const next = reduceDocument(document, {
    type: "saved",
    path,
    rendered: rendered.text,
    source: {
      format: rendered.format,
      path: displayNameFromPath(path),
      byte_length: utf8Length(rendered.text),
      sha256: "",
    },
  });
  return { ok: true, path, text: rendered.text, document: next };
}

function saveDefaultName(document: SimulationDocument): string {
  const authored = document.authored;
  if (authored && typeof authored === "object" && !Array.isArray(authored)) {
    const raw = (authored as { name?: unknown }).name;
    if (typeof raw === "string" && raw.trim()) {
      const safe = raw.trim().replace(/[^A-Za-z0-9_.-]+/g, "_") || "config";
      return `${safe}.yaml`;
    }
  }
  if (document.sourcePath) {
    const parts = document.sourcePath.split(/[/\\]/);
    return parts[parts.length - 1] || "config.yaml";
  }
  return "config.yaml";
}
