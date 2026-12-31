import { describe, expect, it, vi } from "vitest";
import { documentChanges } from "../../src/platform/document_changes.ts";
import type { OpenDocumentResult } from "../../src/platform/document_controller.ts";
import { createEmptyDocument, type SimulationDocument } from "../../src/platform/document_store.ts";
import { changeTexts } from "../../src/platform/value_summary.ts";
import type { FileNotice } from "../../src/workflows/file_notice.ts";
import { createFileSync } from "../../src/workflows/file_sync.ts";

const PATH = "/cases/a.yaml";

function setup(authored: unknown) {
  let busy = false;
  let service = true;
  let file: string | null = JSON.stringify(authored);
  let current: SimulationDocument = { ...createEmptyDocument(), appId: "app", sourcePath: PATH, authored };
  let notice: FileNotice | null = null;
  const confirm = vi.fn().mockResolvedValue(true);
  const saveAs = vi.fn().mockResolvedValue(undefined);
  const sync = createFileSync({
    read: async () => file,
    open: async (path, text): Promise<OpenDocumentResult> => {
      if (!service) return { ok: false, reason: "error", message: "no answer" };
      try {
        const document = { ...createEmptyDocument(), appId: "app", sourcePath: path, authored: JSON.parse(text) as unknown };
        return { ok: true, document, path, text };
      } catch {
        return { ok: false, reason: "parse-failed", message: "line 1 is not right" };
      }
    },
    current: () => current,
    show: (document) => {
      current = document;
    },
    mark: (dirty) => {
      current = { ...current, dirty };
    },
    busy: () => busy,
    notify: (next) => {
      notice = next;
    },
    saveAs,
    confirm,
  });
  sync.know(PATH, file);
  return {
    sync,
    confirm,
    saveAs,
    current: () => current,
    edit: (next: unknown) => (current = { ...current, authored: next, dirty: true }),
    replace: (next: unknown) => (current = { ...createEmptyDocument(), appId: "app", authored: next, dirty: true }),
    write: (text: string | null) => (file = text),
    setBusy: (next: boolean) => (busy = next),
    setService: (next: boolean) => (service = next),
    loseNotice: () => (notice = null),
    notice: () => notice,
    press: (id: string) => notice!.actions.find((action) => action.id === id)!.act(),
  };
}

describe("a file that another program changes", () => {
  it("is shown at once when nothing is unsaved, with what changed and a way back", async () => {
    const view = setup({ strain: 1 });
    await view.sync.look();
    expect(view.notice()).toBeNull();
    view.write('{"strain":2}');
    await view.sync.look();
    expect(view.current()).toMatchObject({ authored: { strain: 2 }, dirty: false });
    expect(view.notice()!.changes).toEqual([{ pointer: "/strain", before: 1, after: 2 }]);
    view.press("go-back");
    expect(view.current()).toMatchObject({ authored: { strain: 1 }, dirty: true });
    expect(view.notice()).toBeNull();
    // The user has seen that version, so a save may write over it.
    expect(view.sync.textOf(PATH)).toBe('{"strain":2}');
  });

  it("asks before it goes back over newer edits", async () => {
    const view = setup({ strain: 1 });
    view.write('{"strain":2}');
    await view.sync.look();
    view.edit({ strain: 3 });
    view.confirm.mockResolvedValue(false);
    view.press("go-back");
    await Promise.resolve();
    expect(view.confirm).toHaveBeenCalledOnce();
    expect(view.current().authored).toEqual({ strain: 3 });
  });

  it("never replaces unsaved changes, and stays unknown to a save until the user decides", async () => {
    const view = setup({ strain: 1 });
    view.edit({ strain: 5 });
    view.write('{"strain":2}');
    await view.sync.look();
    expect(view.current().authored).toEqual({ strain: 5 });
    expect(view.notice()!.changes).toEqual([{ pointer: "/strain", before: 5, after: 2 }]);
    expect(view.sync.textOf(PATH)).toBe('{"strain":1}');
    view.press("keep-mine");
    expect(view.notice()).toBeNull();
    expect(view.current().dirty).toBe(true);
    expect(view.sync.textOf(PATH)).toBe('{"strain":2}');
    view.write('{"strain":7}');
    await view.sync.look();
    view.press("use-file");
    expect(view.current()).toMatchObject({ authored: { strain: 7 }, dirty: false });
  });

  it("says nothing about another layout, a file that is gone, or the same change twice", async () => {
    const view = setup({ strain: 1 });
    view.write('{ "strain": 1 }');
    await view.sync.look();
    view.write(null);
    await view.sync.look();
    expect(view.notice()).toBeNull();
    view.edit({ strain: 5 });
    view.write('{"strain":2}');
    await view.sync.look();
    const first = view.notice();
    await view.sync.look();
    expect(view.notice()).toBe(first);
  });

  it("keeps the version on screen when the new one cannot be read", async () => {
    const view = setup({ strain: 1 });
    view.write("{");
    await view.sync.look();
    expect(view.current().authored).toEqual({ strain: 1 });
    expect(view.notice()!.text).toContain("line 1 is not right");
    view.press("save-elsewhere");
    expect(view.saveAs).toHaveBeenCalledOnce();
    // The only good version is the one on screen, until the file is right again.
    expect(view.current().dirty).toBe(true);
    view.write('{"strain":4}');
    await view.sync.look();
    expect(view.current()).toMatchObject({ authored: { strain: 4 }, dirty: false });
  });

  it("takes the notice away when the change is undone or was only one of layout", async () => {
    for (const back of ['{"strain":1}', '{ "strain": 1 }']) {
      const view = setup({ strain: 1 });
      view.write("{");
      await view.sync.look();
      expect(view.notice()).not.toBeNull();
      view.write(back);
      await view.sync.look();
      expect(view.notice()).toBeNull();
      expect(view.current().dirty).toBe(false);
    }
  });

  it("tries again when the service did not answer", async () => {
    const view = setup({ strain: 1 });
    view.setService(false);
    view.write('{"strain":2}');
    await view.sync.look();
    const first = view.notice();
    await view.sync.look();
    expect(view.notice()).toBe(first);
    view.setService(true);
    await view.sync.look();
    expect(view.current()).toMatchObject({ authored: { strain: 2 }, dirty: false });
  });

  it("waits while the document may not be replaced, and shows an open question in a new shell", async () => {
    const view = setup({ strain: 1 });
    view.write('{"strain":2}');
    view.setBusy(true);
    await view.sync.look();
    expect(view.current().authored).toEqual({ strain: 1 });
    view.setBusy(false);
    view.edit({ strain: 5 });
    await view.sync.look();
    view.loseNotice();
    await view.sync.repaint();
    expect(view.notice()!.actions).toHaveLength(3);
  });

  it("leaves out the default values that the application writes at a save", async () => {
    const view = setup({ strain: 1, dir: "out/" });
    const file = (strain: number, extra = {}): string => JSON.stringify({ strain, dir: "out", halo: false, grid: { n: 1 }, ...extra });
    view.write(file(1));
    view.sync.saved(PATH, file(1), { strain: 1, dir: "out/" });
    view.edit({ strain: 5, dir: "out/" });
    view.write(file(2));
    await view.sync.look();
    expect(view.notice()!.changes).toEqual([{ pointer: "/strain", before: 5, after: 2 }]);
    view.press("keep-mine");
    // A default value that somebody has changed is a change.
    view.write(file(2, { halo: true }));
    await view.sync.look();
    expect(view.notice()!.changes.map((change) => change.pointer)).toEqual(["/strain", "/halo"]);
    // Nothing but the way the file is written.
    view.write(` ${file(5)}`);
    await view.sync.look();
    expect(view.notice()).toBeNull();
    expect(view.current()).toMatchObject({ authored: { strain: 5, dir: "out/" }, dirty: false });
  });

  it("follows edits while the question is open, up to the same content", async () => {
    const view = setup({ strain: 1 });
    view.edit({ strain: 5 });
    view.write('{"strain":2}');
    await view.sync.look();
    view.edit({ strain: 7 });
    await view.sync.look();
    expect(view.notice()!.changes[0]!.before).toBe(7);
    view.edit({ strain: 2 });
    await view.sync.look();
    expect(view.notice()).toBeNull();
    expect(view.current().dirty).toBe(false);
  });

  it("never touches a document that took the place of the file", async () => {
    const view = setup({ strain: 1 });
    view.edit({ strain: 5 });
    view.write('{"strain":2}');
    await view.sync.look();
    const old = view.notice()!;
    view.replace({ example: true });
    await view.sync.repaint();
    expect(view.notice()).toBeNull();
    old.actions.find((action) => action.id === "use-file")!.act();
    expect(view.current().authored).toEqual({ example: true });
  });

  it("keeps a newer question that comes up while the user is asked about going back", async () => {
    const view = setup({ strain: 1 });
    view.write('{"strain":2}');
    await view.sync.look();
    view.edit({ strain: 3 });
    view.confirm.mockImplementation(async () => {
      view.write('{"strain":9}');
      await view.sync.look();
      return true;
    });
    view.press("go-back");
    await vi.waitFor(() => expect(view.notice()!.changes[0]!.after).toBe(9));
    expect(view.current().authored).toEqual({ strain: 3 });
  });

  it("compares an earlier setup with its file, and allows no save before the answer", async () => {
    const view = setup({ strain: 1 });
    view.write('{"strain":2}');
    await view.sync.compare(PATH);
    expect(view.current()).toMatchObject({ authored: { strain: 1 }, dirty: true });
    expect(view.notice()!.title).toContain("different from what you see here");
    expect(view.sync.textOf(PATH)).not.toBe('{"strain":2}');
    const same = setup({ strain: 1 });
    await same.sync.compare(PATH);
    expect(same.current().dirty).toBe(false);
    expect(same.notice()).toBeNull();
  });
});

describe("the differences of two versions", () => {
  it("goes into blocks and lists of blocks, and takes other lists as one value", () => {
    const before = { a: { b: 1, c: null }, list: [{ x: 1 }, { x: 2 }], dims: [1, 2] };
    const after = { a: { b: 2 }, list: [{ x: 1 }, { x: 3 }], dims: [1, 3], new: true };
    expect(documentChanges(before, after)).toEqual([
      { pointer: "/a/b", before: 1, after: 2 },
      { pointer: "/list/1/x", before: 2, after: 3 },
      { pointer: "/dims", before: [1, 2], after: [1, 3] },
      { pointer: "/new", before: undefined, after: true },
    ]);
  });

  it("names a block that was put in or taken out, not the whole list", () => {
    const [a, b, c] = [{ x: 1 }, { x: 2 }, { x: 3 }];
    expect(documentChanges([a, c], [a, b, c])).toEqual([{ pointer: "/1", before: undefined, after: b }]);
    expect(documentChanges([a, b], [a])).toEqual([{ pointer: "/1", before: b, after: undefined }]);
  });

  it("shows two long values where they differ", () => {
    const [before, after] = changeTexts(`${"a".repeat(60)}1`, `${"a".repeat(60)}2`);
    expect(before).not.toBe(after);
  });
});
