/** Reject extra fields that could smuggle markup or executable payloads. */

export const FORBIDDEN_PAYLOAD_KEYS: ReadonlySet<string> = new Set([
  "bundle",
  "cmd",
  "command",
  "css",
  "eval",
  "exec",
  "html",
  "iframe",
  "innerhtml",
  "javascript",
  "js",
  "jsx",
  "markup",
  "script",
  "scripts",
  "shell",
  "style",
  "styles",
  "stylesheet",
  "template_html",
  "webview",
]);

const EXECUTABLE_VALUE =
  /<\s*(script|style|iframe|html|body|link|object|embed|svg)\b|javascript:|data:text\/html|\bon(click|load|error|mouseover|focus)\s*=/i;

export function normalizeForbiddenKey(key: string): string {
  return key.trim().toLowerCase().replace(/-/g, "_");
}

export function escapePointerToken(token: string): string {
  return token.replace(/~/g, "~0").replace(/\//g, "~1");
}

export function findExecutablePayloads(data: unknown, prefix = ""): string[] {
  const found: string[] = [];
  if (data !== null && typeof data === "object" && !Array.isArray(data)) {
    for (const [key, value] of Object.entries(data as Record<string, unknown>)) {
      const child = `${prefix}/${escapePointerToken(String(key))}`;
      if (FORBIDDEN_PAYLOAD_KEYS.has(normalizeForbiddenKey(String(key)))) {
        found.push(child);
      }
      found.push(...findExecutablePayloads(value, child));
    }
    return found;
  }
  if (Array.isArray(data)) {
    data.forEach((value, index) => {
      found.push(...findExecutablePayloads(value, `${prefix}/${index}`));
    });
    return found;
  }
  if (typeof data === "string" && EXECUTABLE_VALUE.test(data)) {
    found.push(prefix);
  }
  return found;
}

export function rejectExecutablePayloads(data: unknown, label: string): void {
  const offenders = findExecutablePayloads(data);
  if (offenders.length > 0) {
    throw new Error(
      `${label} carries executable or presentational payload at ${JSON.stringify(offenders)}; ` +
        "providers send data, and the client owns the interface (D-012)"
    );
  }
}
