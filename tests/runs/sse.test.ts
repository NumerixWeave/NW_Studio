import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

import { parseSseFrames } from "../../src/platform/run_client.ts";
import { decodeRunEvent } from "../../src/platform/run_store.ts";
import { bytesFrom, enc, runEvent, sse, started, streamFrom } from "./helpers.ts";

async function framesOf(chunks: string[]) {
  const reader = streamFrom(chunks).getReader();
  const frames = [];
  for await (const frame of parseSseFrames(reader)) frames.push(frame);
  return frames;
}

describe("structured SSE framing", () => {
  it("parses id, event, and JSON data frames", async () => {
    const event = runEvent({ kind: "started", sequence: 0 });
    const frames = await framesOf([sse(event)]);
    expect(frames).toEqual([
      { event: "started", data: JSON.stringify(event), id: "0" },
    ]);
  });

  it("parses CRLF-delimited frames", async () => {
    const event = runEvent({ kind: "log", sequence: 1, log: { stream: "stdout", text: "ok" } });
    const raw = `id: 1\r\nevent: log\r\ndata: ${JSON.stringify(event)}\r\n\r\n`;
    const frames = await framesOf([raw]);
    expect(frames[0]?.event).toBe("log");
    expect(JSON.parse(frames[0]!.data).log.text).toBe("ok");
  });

  it("reassembles frames split across chunk boundaries", async () => {
    const event = runEvent({ kind: "started", sequence: 0 });
    const raw = sse(event);
    const mid = Math.floor(raw.length / 2);
    const frames = await framesOf([raw.slice(0, mid), raw.slice(mid)]);
    expect(frames).toHaveLength(1);
    expect(decodeRunEvent(frames[0]!.data).ok).toBe(true);
  });

  it("defaults the event name, joins multi-line data, and skips comments", async () => {
    const frames = await framesOf([": keep-alive\n\n", "data: one\ndata: two\n\n"]);
    expect(frames).toEqual([
      { event: "message", data: "", id: undefined },
      { event: "message", data: "one\ntwo", id: undefined },
    ]);
  });

  it("flushes a final frame that ends without a blank line at end of stream", async () => {
    const event = runEvent({ kind: "completed", sequence: 3, exit_code: 0 });
    const raw = sse(event).trimEnd();
    const frames = await framesOf([sse(started), raw]);
    expect(frames.map((frame) => frame.event)).toEqual(["started", "completed"]);
    expect(frames[1]?.id).toBe("3");
  });

  it("reassembles a split UTF-8 sequence", async () => {
    const event = runEvent({
      kind: "log",
      sequence: 1,
      log: { stream: "stdout", text: "café ✓" },
    });
    const raw = enc.encode(sse(event));
    const splitAt = raw.indexOf(0xc3) + 1;
    expect(splitAt).toBeGreaterThan(1);
    const reader = bytesFrom([raw.slice(0, splitAt), raw.slice(splitAt)]).getReader();
    const frames = [];
    for await (const frame of parseSseFrames(reader)) frames.push(frame);
    const decoded = decodeRunEvent(frames[0]!.data);
    expect(decoded.ok).toBe(true);
    if (decoded.ok) expect(decoded.event.log?.text).toBe("café ✓");
  });
});
