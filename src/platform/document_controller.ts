/**
 * Provider-owned open/save lifecycle.
 *
 * Open: native dialog → recognize → resolve ambiguity → parse → evaluate → store.
 * Save: native dialog → provider render → write RenderResult.text.
 * TypeScript never serializes application YAML.
 */

import { refusalDiagnostics, refusalMessage } from "./run_options.ts";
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
import { pathForService, refusedFolder } from "./readable_folders.ts";
import { pickDocument, pickSavePath, readTextFile, writeTextFile } from "../tauri.ts";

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

/** `folder` is set when the service may not read the document until the user adds that folder. */
export type OpenDocumentFailure =
  | { ok: false; reason: "cancelled" | "unrecognized" | "ambiguous-cancelled" | "parse-failed" | "error"; message: string; folder?: string };

/** `path` and `text` are the file as it was read; `folder` holds an input that the service may not read yet. */
export type OpenDocumentSuccess = { ok: true; document: SimulationDocument; path: string; text: string; folder?: string };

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
    pickOpenPath: () => pickDocument(),
    pickSavePath: (defaultName) => pickSavePath(defaultName),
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
    path: pathForService(path),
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
    return { ok: false, reason: "error", message: refusalText(err), folder: refusedFolder(err) };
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
    return { ok: false, reason: "error", message: refusalText(err), folder: refusedFolder(err) };
  }

  if (!parsed.ok || parsed.document == null) {
    return { ok: false, reason: "parse-failed", message: withReasons("the application could not read the document", parsed.diagnostics ?? []) };
  }

  let document = documentFromEnvelope(parsed.document, {
    sourcePath: path,
    dirty: false,
  });

  try {
    const evaluation = await transport.request<EvaluationResult>(
      `/api/apps/${encodeURIComponent(appId)}/documents/evaluate`,
      { document: envelopeForService(document) }
    );
    document = reduceDocument(document, { type: "evaluate", result: evaluation });
  } catch (err) {
    const folder = refusedFolder(err);
    // An input file is out of reach. The user can still correct its path in the document.
    if (folder !== "") return { ok: true, document, path, text: content, folder };
    return { ok: false, reason: "error", message: refusalText(err) };
  }

  return { ok: true, document, path, text: content };
}

/** The document as the service takes it; an older one refuses the full path of a document. */
export function envelopeForService(document: SimulationDocument): ReturnType<typeof toDocumentEnvelopeInput> {
  const envelope = toDocumentEnvelopeInput(document);
  const path = envelope.source?.path;
  return envelope.source && path ? { ...envelope, source: { ...envelope.source, path: pathForService(path) } } : envelope;
}

/** What the service says about a document it refuses, with the fields at fault. */
function refusalText(err: unknown): string {
  return withReasons(refusalMessage(err), refusalDiagnostics(err).document);
}

function withReasons(message: string, findings: readonly { message: string; pointer?: string }[]): string {
  const shown = findings.slice(0, 3).map((item) => (item.pointer ? `${item.pointer}: ${item.message}` : item.message));
  if (findings.length > shown.length) shown.push(`and ${findings.length - shown.length} more`);
  return shown.length === 0 ? message : `${message} (${shown.join("; ")})`;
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
        // The text does not depend on where the document is, and that may be a folder which the
        // service must not read.
        document: { ...toDocumentEnvelopeInput(document), source: null },
        format: sourceFormatFromPath(path),
        profile: "canonical",
        use_normalized: false,
      }
    );
  } catch (err) {
    return { ok: false, reason: "error", message: refusalText(err) };
  }

  try {
    await io.writeText(path, rendered.text);
  } catch (err) {
    return { ok: false, reason: "error", message: String(err) };
  }

  // An example names its input files relative to the provider's folder, which a new file does not change.
  const inputs = inputFolder(document) === null ? path : document.source!.path!;
  const next = reduceDocument(document, {
    type: "saved",
    path,
    rendered: rendered.text,
    source: {
      format: rendered.format,
      path: inputs,
      byte_length: utf8Length(rendered.text),
      sha256: "",
    },
  });
  return { ok: true, path, text: rendered.text, document: next };
}

/** Provider folder that relative input files of a document from an example are read from. */
export function inputFolder(document: SimulationDocument): string | null {
  const path = document.source?.path ?? "";
  const end = path.lastIndexOf("/");
  return end > 0 && !/^(\/|[A-Za-z]:)/.test(path) ? path.slice(0, end) : null;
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
