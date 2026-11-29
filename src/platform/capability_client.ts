/**
 * Authenticated capability-protocol transport and version negotiation.
 * Provider/document calls are refused until `GET /api/healthz` and
 * `GET /api/system` have succeeded.
 */

import { api, apiStreamRequest } from "../tauri.ts";
import type {
  ErrorEnvelope,
  HealthResponse,
  RecoveryHint,
  SemanticVersion,
  SystemMetadataResponse,
} from "./api.generated.ts";

export type {
  AppInventory,
  ErrorEnvelope,
  HealthResponse,
  SemanticVersion,
  SystemMetadataResponse,
} from "./api.generated.ts";

export const HEALTHZ_PATH = "/api/healthz";
export const SYSTEM_PATH = "/api/system";
export const CAPABILITY_SERVICE_NAME = "NumerixWeave capability service";

/** Protocol version this Studio build was generated against. */
export const REQUIRED_PROTOCOL: SemanticVersion = {
  major: 1,
  minor: 0,
  patch: 0,
};

const NEGOTIATION_PATHS = new Set([HEALTHZ_PATH, SYSTEM_PATH]);

export interface CapabilityTransport {
  request<T>(path: string, init?: RequestInit): Promise<T>;
}

export interface NegotiationResult {
  health: HealthResponse;
  system: SystemMetadataResponse;
  protocol: SemanticVersion;
}

export class ProtocolNegotiationError extends Error {
  readonly envelope: ErrorEnvelope;

  constructor(message: string, extras: Partial<ErrorEnvelope> = {}) {
    super(message);
    this.name = "ProtocolNegotiationError";
    this.envelope = {
      code: extras.code ?? "incompatible_protocol",
      message,
      producer_version: extras.producer_version ?? REQUIRED_PROTOCOL,
      pointer: extras.pointer ?? "",
      details: extras.details ?? {},
      recovery_hints: extras.recovery_hints ?? defaultRecoveryHints(),
    };
  }
}

export function createCapabilityTransport(): CapabilityTransport {
  return {
    request<T>(path: string, init?: RequestInit): Promise<T> {
      return api<T>(path, undefined, init);
    },
  };
}

export function isIncompatibleMajor(
  provided: SemanticVersion,
  required: SemanticVersion = REQUIRED_PROTOCOL
): boolean {
  return provided.major !== required.major;
}

export function isCompatibleMinor(
  provided: SemanticVersion,
  required: SemanticVersion = REQUIRED_PROTOCOL
): boolean {
  return !isIncompatibleMajor(provided, required);
}

/**
 * Inclusive-min / optional exclusive-max range, matching the published
 * protocol CompatibilityRange predicate. Different majors are never in range.
 */
export function protocolRangeContains(
  provided: SemanticVersion,
  minInclusive: SemanticVersion = REQUIRED_PROTOCOL,
  maxExclusive?: SemanticVersion
): boolean {
  if (provided.major !== minInclusive.major) return false;
  if (compareVersions(provided, minInclusive) < 0) return false;
  return !(maxExclusive !== undefined && compareVersions(provided, maxExclusive) >= 0);
}

let negotiated: NegotiationResult | null = null;

export function getNegotiatedProtocol(): NegotiationResult | null {
  return negotiated;
}

export function requireNegotiatedProtocol(): NegotiationResult {
  if (negotiated === null) {
    throw new ProtocolNegotiationError(
      "capability protocol has not been negotiated",
      { code: "protocol_not_negotiated" }
    );
  }
  return negotiated;
}

/** @internal — tests reset module state between cases. */
export function _resetNegotiationForTest(): void {
  negotiated = null;
}

/**
 * GET /api/healthz then GET /api/system. Compatible minors are accepted;
 * an incompatible major fails before provider discovery or app selection.
 */
export async function negotiateCapabilityProtocol(
  transport: CapabilityTransport = createCapabilityTransport()
): Promise<NegotiationResult> {
  negotiated = null;

  const health = await requestNegotiation<HealthResponse>(
    transport,
    HEALTHZ_PATH,
    "health_failed"
  );
  const healthVersion = readVersion(health, HEALTHZ_PATH);
  assertService(health.service, HEALTHZ_PATH);
  if (health.status !== "ok") {
    throw new ProtocolNegotiationError(
      `capability service health status is ${health.status}`,
      { code: "health_failed", producer_version: healthVersion }
    );
  }
  refuseIncompatible(healthVersion, HEALTHZ_PATH);

  const system = await requestNegotiation<SystemMetadataResponse>(
    transport,
    SYSTEM_PATH,
    "system_failed"
  );
  const systemVersion = readVersion(system, SYSTEM_PATH);
  assertService(system.service, SYSTEM_PATH);
  refuseIncompatible(systemVersion, SYSTEM_PATH);

  negotiated = { health, system, protocol: systemVersion };
  return negotiated;
}

/**
 * Authenticated protocol request. Every path except the negotiation paths
 * requires a successful healthz+system handshake.
 */
export async function capabilityRequest<T>(
  path: string,
  body?: unknown,
  init?: RequestInit
): Promise<T> {
  if (!NEGOTIATION_PATHS.has(path)) {
    requireNegotiatedProtocol();
  }
  return api<T>(path, body, init);
}

/** Streaming protocol request. Negotiation is required, same as JSON calls. */
export async function capabilityStream(
  path: string,
  init?: RequestInit
): Promise<Response> {
  requireNegotiatedProtocol();
  return apiStreamRequest(path, init);
}

function defaultRecoveryHints(): RecoveryHint[] {
  return [
    {
      action: "locate_python",
      message:
        "Select a Python environment with a compatible NumerixWeave capability service.",
    },
  ];
}

function compareVersions(left: SemanticVersion, right: SemanticVersion): number {
  const a = [left.major, left.minor, left.patch ?? 0];
  const b = [right.major, right.minor, right.patch ?? 0];
  for (let i = 0; i < 3; i += 1) {
    if (a[i] !== b[i]) return a[i] - b[i];
  }
  return 0;
}

function formatVersion(version: SemanticVersion): string {
  return `${version.major}.${version.minor}.${version.patch ?? 0}`;
}

async function requestNegotiation<T>(
  transport: CapabilityTransport,
  path: string,
  code: string
): Promise<T> {
  try {
    return await transport.request<T>(path);
  } catch (err) {
    throw new ProtocolNegotiationError(`GET ${path} failed`, {
      code,
      details: { cause: err instanceof Error ? err.message : String(err) },
    });
  }
}

function readVersion(payload: { protocol_version?: SemanticVersion }, path: string): SemanticVersion {
  const version = payload.protocol_version;
  if (
    version === undefined ||
    typeof version.major !== "number" ||
    typeof version.minor !== "number"
  ) {
    throw new ProtocolNegotiationError(`GET ${path} omitted protocol_version`, {
      code: path === HEALTHZ_PATH ? "health_failed" : "system_failed",
    });
  }
  return {
    major: version.major,
    minor: version.minor,
    patch: typeof version.patch === "number" ? version.patch : 0,
  };
}

function assertService(service: string | undefined, path: string): void {
  if (service !== CAPABILITY_SERVICE_NAME) {
    throw new ProtocolNegotiationError(
      `GET ${path} is not a NumerixWeave capability service`,
      { code: path === HEALTHZ_PATH ? "health_failed" : "system_failed" }
    );
  }
}

function refuseIncompatible(provided: SemanticVersion, path: string): void {
  if (protocolRangeContains(provided, REQUIRED_PROTOCOL)) return;
  throw new ProtocolNegotiationError(
    `capability protocol ${formatVersion(provided)} is incompatible with required ${formatVersion(REQUIRED_PROTOCOL)}`,
    {
      code: "incompatible_protocol",
      producer_version: provided,
      details: { path, provided, required: REQUIRED_PROTOCOL },
    }
  );
}
