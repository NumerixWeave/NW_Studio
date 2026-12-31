/**
 * Keeps the open document and its file together when another program, for example an AI
 * assistant or an editor, changes the file.
 *
 * Studio remembers the text that it last read or wrote. A file with another text was changed
 * outside, and saving over it without a word would lose that change.
 */

import type { AppId } from "../platform/app_catalog.ts";
import { documentChanges, type DocumentChange } from "../platform/document_changes.ts";
import type { OpenDocumentResult } from "../platform/document_controller.ts";
import { jsonEqual, type SimulationDocument } from "../platform/document_store.ts";
import type { FileNotice } from "./file_notice.ts";

export interface FileSyncOptions {
  /** The text of a file, null when there is no such file. */
  read: (path: string) => Promise<string | null>;
  /** Make a document of a text without asking the user anything. */
  open: (path: string, text: string, appId: AppId | null) => Promise<OpenDocumentResult>;
  current: () => SimulationDocument;
  /** Put another version in place of the current one; the user stays where they are. */
  show: (document: SimulationDocument) => void;
  /** Say whether the current document has unsaved changes. */
  mark: (dirty: boolean) => void;
  notify: (notice: FileNotice | null) => void;
  /** The user is typing, or the document is being saved or started: nothing may replace it now. */
  busy: () => boolean;
  saveAs: () => Promise<void>;
  confirm: (question: string, agree: string) => Promise<boolean>;
}

export interface FileSync {
  /** The document on screen is this file with this text. */
  know(path: string, text: string): void;
  /** The document was written as this text, which can spell out more than the document does. */
  saved(path: string, text: string, authored: unknown): void;
  /** The document on screen claims to be this file, but Studio has not read the file. */
  compare(path: string): Promise<void>;
  /** The document on screen has no file. */
  forget(): void;
  /**
   * The text that a save may replace; undefined for a file that is not the open one. A file with
   * a change that the user has not decided about never has this text.
   */
  textOf(path: string): string | undefined;
  /** Look at the file once. */
  look(): Promise<void>;
  /**
   * Show the file as it is now, in place of a clean document. For a change that the user has
   * allowed in Studio: there is nothing to decide and no notice.
   */
  adopt(): Promise<readonly DocumentChange[]>;
  /** Show the notice again, in a new shell. */
  repaint(): Promise<void>;
}

interface KnownFile {
  path: string;
  /** Null while Studio has not seen the file. */
  text: string | null;
}

interface Undecided {
  text: string;
  /** Why the text could not be read; "" when it could. */
  message: string;
  /** The text may be readable at the next look. */
  retry: boolean;
  /** The version in the file, and the one in Studio that the notice compares it with. */
  theirs?: SimulationDocument;
  mine?: unknown;
}

export function createFileSync(options: FileSyncOptions): FileSync {
  let known: KnownFile | null = null;
  /** The change that the user has to decide about. */
  let undecided: Undecided | null = null;
  /** What the document held when it was marked as unsaved only because its file is unreadable. */
  let heldClean: unknown;
  let notice: FileNotice | null = null;
  /**
   * Differences that come from writing the file, not from another program: an application writes
   * its default values too. They are found out when the file has changed.
   */
  let written: DocumentChange[] = [];
  let writtenFrom: { text: string; authored: unknown } | null = null;
  let looking = false;

  function tell(next: FileNotice | null): void {
    notice = next;
    options.notify(next);
  }

  function settle(path: string, text: string | null): void {
    known = { path, text };
    undecided = null;
    heldClean = undefined;
    tell(null);
  }

  function start(path: string, text: string | null): void {
    settle(path, text);
    written = [];
    writtenFrom = null;
  }

  async function findWritten(path: string): Promise<void> {
    const from = writtenFrom;
    if (from === null) return;
    const result = await options.open(path, from.text, options.current().appId);
    if (!result.ok || writtenFrom !== from) return;
    written = documentChanges(from.authored, result.document.authored);
    writtenFrom = null;
  }

  /** What another program or the user has changed. */
  function differences(mine: SimulationDocument, theirs: SimulationDocument): DocumentChange[] {
    return documentChanges(mine.authored, theirs.authored).filter(
      (change) => !written.some((own) => jsonEqual({ ...own }, { ...change }))
    );
  }

  function forget(): void {
    known = null;
    written = [];
    writtenFrom = null;
    undecided = null;
    heldClean = undefined;
    tell(null);
  }

  function isOpen(path: string | null): boolean {
    return path !== null && options.current().sourcePath === path;
  }

  function isClean(document: SimulationDocument): boolean {
    return !document.dirty || (heldClean !== undefined && jsonEqual(heldClean, document.authored));
  }

  async function look(): Promise<void> {
    if (looking || options.busy()) return;
    const before = known;
    if (before === null) return;
    if (!isOpen(before.path)) {
      // An example or another application took its place.
      forget();
      return;
    }
    looking = true;
    try {
      const text = await options.read(before.path).catch(() => null);
      // Some programs replace a file by removing it first. A file that is gone cannot be lost.
      if (text === null || known !== before) return;
      if (text === before.text) {
        if (undecided === null) return;
        const clean = isClean(options.current());
        settle(before.path, text);
        if (clean) options.mark(false);
        return;
      }
      if (undecided !== null && undecided.text === text && !undecided.retry) {
        // The user goes on editing while the question is open.
        const { theirs, mine } = undecided;
        if (theirs && !jsonEqual(mine, options.current().authored)) compareWith(before, text, theirs);
        return;
      }
      const result = await options.open(before.path, text, options.current().appId);
      if (result.ok) await findWritten(before.path);
      // Another document was opened, this one was saved, or it may not be replaced just now.
      if (known !== before || !isOpen(before.path) || options.busy()) return;
      changed(before, text, result);
    } finally {
      looking = false;
    }
  }

  function changed(before: KnownFile, text: string, result: OpenDocumentResult): void {
    const { path } = before;
    const mine = options.current();
    if (!result.ok) {
      // The service may be restarting, so the same text is worth another try.
      const retry = result.reason === "error";
      const same = undecided !== null && undecided.text === text && undecided.message === result.message;
      undecided = { text, retry, message: result.message };
      if (same) return;
      if (!mine.dirty) {
        // The version on screen may exist nowhere else now.
        heldClean = mine.authored;
        options.mark(true);
      }
      tell({
        title: retry
          ? "This file was changed outside Studio, and Studio could not read it yet"
          : "This file was changed outside Studio and cannot be read now",
        text: `What you see here is the version before.${retry ? " Studio tries again." : ""} ${result.message}`,
        ours: "In Studio",
        changes: [],
        actions: [keepMine(path, text), saveMineElsewhere],
      });
      return;
    }
    compareWith(before, text, result.document);
  }

  function compareWith(before: KnownFile, text: string, theirs: SimulationDocument): void {
    const { path } = before;
    const mine = options.current();
    const changes = differences(mine, theirs);
    if (theirs.appId === mine.appId && changes.length === 0) {
      // Only the layout or the comments are different.
      settle(path, text);
      if (mine.dirty) options.mark(false);
      return;
    }
    if (!isClean(mine)) {
      undecided = { text, message: "", retry: false, theirs, mine: mine.authored };
      tell({
        title:
          before.text === null
            ? "The file of this case is different from what you see here"
            : "This file was changed outside Studio, and you have unsaved changes",
        text: "Nothing is lost yet. Studio saves nothing over the file until you choose.",
        ours: "In Studio",
        changes,
        actions: [
          {
            id: "use-file",
            label: "Use the file",
            act: () => {
              if (!isOpen(path)) return;
              start(path, text);
              options.show(theirs);
            },
          },
          keepMine(path, text),
          saveMineElsewhere,
        ],
      });
      return;
    }
    const writtenBefore = written;
    start(path, text);
    options.show(theirs);
    tell({
      title: "This file was changed outside Studio",
      text: "You had no unsaved changes, so Studio shows the new version. These settings are different:",
      ours: "Before",
      changes,
      actions: [
        { id: "accept", label: "OK", act: () => tell(null) },
        { id: "go-back", label: "Go back to the version before", act: () => void goBack(mine, theirs, writtenBefore) },
      ],
    });
  }

  async function goBack(
    before: SimulationDocument,
    theirs: SimulationDocument,
    writtenBefore: DocumentChange[]
  ): Promise<void> {
    const shown = notice;
    const edited = !jsonEqual(options.current().authored, theirs.authored);
    if (edited && !(await options.confirm("Discard what you have changed since, and go back?", "Go back"))) return;
    // The file changed once more, or another document was opened, during the question.
    if (notice !== shown || !isOpen(theirs.sourcePath)) return;
    tell(null);
    // The file keeps the other version until the user saves.
    written = writtenBefore;
    options.show({ ...before, dirty: true });
  }

  function keepMine(path: string, text: string): FileNotice["actions"][number] {
    return {
      id: "keep-mine",
      label: "Keep what is in Studio",
      act: () => {
        if (!isOpen(path)) return;
        settle(path, text);
        options.mark(true);
      },
    };
  }

  const saveMineElsewhere = {
    id: "save-elsewhere",
    label: "Save mine as a new file",
    act: () => void options.saveAs(),
  };

  async function adopt(): Promise<readonly DocumentChange[]> {
    const before = known;
    if (before === null) return [];
    const text = await options.read(before.path);
    if (text === null) throw new Error("the file is gone");
    const result = await options.open(before.path, text, options.current().appId);
    if (!result.ok) throw new Error(result.message);
    await findWritten(before.path);
    if (known !== before || !isOpen(before.path)) return [];
    const changes = differences(options.current(), result.document);
    start(before.path, text);
    options.show(result.document);
    return changes;
  }

  return {
    know: start,
    adopt,
    saved(path, text, authored) {
      start(path, text);
      writtenFrom = { text, authored };
    },
    async compare(path) {
      start(path, null);
      options.mark(true);
      await look();
    },
    forget,
    // No file has a null character for its text, so a save over a file never seen is refused.
    textOf: (path) => (known?.path === path ? (known.text ?? "\0") : undefined),
    look,
    async repaint() {
      if (known && !isOpen(known.path)) forget();
      options.notify(notice);
      // Another service may be able to read what the one before could not.
      if (undecided && undecided.message !== "") undecided.retry = true;
      await look();
    },
  };
}
