import { beforeEach, describe, expect, it, vi } from "vitest";

type EventHandler = (event: { payload: string }) => void;

const eventHandlers = vi.hoisted(() => new Map<string, EventHandler>());

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({
  open: vi.fn(),
  save: vi.fn(),
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(
    async (name: string, handler: EventHandler): Promise<(() => void)> => {
      eventHandlers.set(name, handler);
      return () => {};
    }
  ),
}));

import { invoke } from "@tauri-apps/api/core";
import { _resetWiredForTest, wireOnce } from "../src/main.ts";

const APP_SHELL = `
  <div id="app-banner" data-visible="false" data-kind="info">
    <span id="banner-message"></span>
    <button id="btn-banner-action"></button>
    <button id="btn-banner-dismiss"></button>
  </div>
  <span id="header-status"></span>
  <span id="footer-status"></span>
`;

const EXPECTED_FAILURES = [
  ["sidecar://service-not-installed", "not installed"],
  ["sidecar://missing-server-dependencies", "server dependencies are missing"],
  ["sidecar://incompatible-protocol", "protocol is incompatible"],
  ["sidecar://no-providers", "No NumerixWeave capability providers"],
  ["sidecar://broken-providers", "providers could not be loaded"],
  ["sidecar://probe-failed", "preflight failed"],
] as const;

describe("capability backend failure events", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    eventHandlers.clear();
    _resetWiredForTest();
    document.body.innerHTML = APP_SHELL;
  });

  it("registers and renders every provider-neutral launch failure distinctly", async () => {
    await wireOnce();

    for (const [eventName, expectedMessage] of EXPECTED_FAILURES) {
      const handler = eventHandlers.get(eventName);
      expect(handler, `${eventName} listener`).toBeTypeOf("function");

      handler?.({ payload: "native diagnostic" });

      const banner = document.getElementById("app-banner")!;
      const message = document.getElementById("banner-message")!.textContent ?? "";
      expect(banner.dataset["visible"]).toBe("true");
      expect(banner.dataset["kind"]).toBe("error");
      expect(message).toContain(expectedMessage);
      expect(message).toContain("native diagnostic");
      expect(message).not.toContain("TiFEM");
      expect(document.getElementById("header-status")?.dataset["status"]).toBe(
        "error"
      );

      const action = document.getElementById("btn-banner-action")!;
      expect(action.style.display).not.toBe("none");
      expect(action.textContent).toBe("Locate Python…");
      expect(action.textContent).not.toContain("TiFEM");
    }
  });

  it.each([...EXPECTED_FAILURES, ["sidecar://unhealthy", "native diagnostic"]] as const)(
    "shows the runs below the reason when %s comes before the forms",
    async (eventName, expectedMessage) => {
      document.body.innerHTML = `${APP_SHELL}<div id="app-body"></div>`;
      vi.mocked(invoke).mockImplementation(async (command) => (command === "list_runs" ? { runs: [], problem: null } : undefined));
      await wireOnce();
      eventHandlers.get(eventName)!({ payload: "native diagnostic" });
      await new Promise((resolve) => setTimeout(resolve, 0));
      const notice = document.querySelector("[data-boot-state]")!;
      expect(notice.textContent).toContain(expectedMessage);
      expect(notice.textContent).toContain("native diagnostic");
      expect(document.querySelector("[data-runs-page]")).not.toBeNull();
      // The banner would only say it twice.
      expect(document.getElementById("app-banner")!.dataset["visible"]).toBe("false");
    }
  );
});
