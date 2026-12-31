/** Short text for a value of the configuration, for headings and closed sections. */

const MAX_TEXT = 40;
const MAX_PARTS = 5;

export function short(text: string): string {
  if (text.length <= MAX_TEXT) return text;
  // The end of a path names the file.
  if (/[\\/]/.test(text) && !/\s{2}|, /.test(text)) return `…${text.slice(1 - MAX_TEXT)}`;
  return `${text.slice(0, MAX_TEXT - 1)}…`;
}

export function readable(name: string): string {
  return name.replace(/_/g, " ");
}

/** A value in a sentence, for example in "before → after". */
export function valueText(value: unknown): string {
  return short(fullText(value));
}

/** Texts for two versions of a value, which show where they differ also when both are long. */
export function changeTexts(before: unknown, after: unknown): [string, string] {
  const [old, now] = [fullText(before), fullText(after)];
  if (old === now || short(old) !== short(now)) return [short(old), short(now)];
  let same = 0;
  while (old[same] === now[same]) same += 1;
  const start = Math.max(0, same - 10);
  const part = (text: string): string => {
    const end = start + MAX_TEXT - 2;
    return `${start > 0 ? "…" : ""}${text.slice(start, end)}${end < text.length ? "…" : ""}`;
  };
  return [part(old), part(now)];
}

/** A value with everything in it, however long. */
export function wholeText(value: unknown): string {
  return value !== null && typeof value === "object" ? JSON.stringify(value) : fullText(value);
}

function fullText(value: unknown): string {
  if (value === null || value === undefined) return "not set";
  if (typeof value === "boolean") return value ? "on" : "off";
  if (typeof value === "string") return value;
  if (typeof value === "object" && !Array.isArray(value)) return itemText(value) || JSON.stringify(value);
  return JSON.stringify(value);
}

/** Text says enough by itself; a number or a switch needs its name. */
export function leafText(value: unknown, label: string): string {
  if (typeof value === "string") return short(value);
  if (typeof value === "boolean") return `${label} ${value ? "on" : "off"}`;
  return `${label} ${String(value)}`;
}

/** The plain values of a list item, then the names of the blocks it has. */
export function itemText(item: unknown, skip = ""): string {
  if (item === null || typeof item !== "object") return item === null || item === undefined ? "" : short(String(item));
  const parts: string[] = [];
  const blocks: string[] = [];
  for (const [name, value] of Object.entries(item)) {
    if (name === skip || value === null || value === undefined || value === "") continue;
    if (Array.isArray(value)) {
      const plain = value.every((entry) => entry === null || typeof entry !== "object");
      const text = plain ? value.join(", ") : String(value.length);
      if (value.length > 0) parts.push(plain && typeof value[0] === "string" ? short(text) : `${readable(name)} ${short(text)}`);
    } else if (typeof value === "object") {
      const record = value as Record<string, unknown>;
      const kind = [record["type"], record["kind"]].find((entry) => typeof entry === "string");
      blocks.push(kind === undefined ? readable(name) : `${readable(name)} ${short(String(kind))}`);
    }
    else parts.push(leafText(value, readable(name)));
  }
  return [...parts, ...blocks].slice(0, MAX_PARTS).join(" · ");
}
