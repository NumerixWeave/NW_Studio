import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

import { open } from "@tauri-apps/plugin-dialog";
import {
  FileFilterError,
  fileFiltersFromOperations,
  parseFileFilterDescriptors,
  requireFileFilterDescriptors,
  resolveDialogFileFilters,
} from "../../src/platform/file_filters.ts";
import { openNativeFileDialog } from "../../src/tauri.ts";
import { meshInspectOperation, voxelInspectOperation } from "./helpers.ts";

const mockOpen = vi.mocked(open);

describe("dynamic native file filters", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("reads mesh and voxel filters from provider operations, not hardcoded lists", () => {
    const mesh = fileFiltersFromOperations([meshInspectOperation()], "mesh");
    expect(mesh).toEqual([
      {
        label: "Finite-element mesh",
        extensions: ["inp", "msh", "vtu"],
        mediaTypes: ["application/vnd.abaqus", "application/vnd.gmsh", "model/vnd.vtu"],
      },
    ]);
    const voxel = fileFiltersFromOperations([voxelInspectOperation()], "voxel_grid");
    expect(voxel[0]?.extensions).toEqual(["npy", "h5", "tif"]);
    expect(voxel[0]?.extensions).not.toEqual(expect.arrayContaining(["inp", "msh", "vtu"]));
  });

  it("drops wildcards, path separators, and empty descriptors", () => {
    const parsed = parseFileFilterDescriptors([
      { label: "All files", extensions: ["*"] },
      { label: "Escape", extensions: ["../etc", "inp;rm"] },
      { label: "a/b", extensions: ["npy"] },
      { name: "Safe volume", extensions: [".NPY", "h5"] },
    ]);
    expect(parsed).toEqual([
      { label: "Safe volume", extensions: ["npy", "h5"], mediaTypes: [] },
    ]);
    expect(() => requireFileFilterDescriptors([{ label: "All", extensions: ["*"] }])).toThrow(
      FileFilterError
    );
  });

  it("lets widget extras narrow provider filters but never widen them", () => {
    const narrowed = resolveDialogFileFilters({
      operations: [meshInspectOperation()],
      extras: [{ label: "Abaqus", extensions: ["inp", "npy"] }],
    });
    expect(narrowed[0]?.extensions).toEqual(["inp"]);
    const widened = resolveDialogFileFilters({
      operations: [meshInspectOperation()],
      extras: [{ label: "Voxel", extensions: ["npy"] }],
    });
    expect(widened).toEqual([]);
  });

  it("opens the native dialog only after filters validate", async () => {
    mockOpen.mockResolvedValue(null);
    await openNativeFileDialog({
      filters: fileFiltersFromOperations([voxelInspectOperation()]),
    });
    expect(mockOpen).toHaveBeenCalledOnce();
    const args = mockOpen.mock.calls[0]?.[0] as {
      filters: { name: string; extensions: string[] }[];
    };
    expect(args.filters).toEqual([{ name: "Voxel volume", extensions: ["npy", "h5", "tif"] }]);

    mockOpen.mockClear();
    await expect(
      openNativeFileDialog({ filters: [{ label: "All", extensions: ["*"] }] })
    ).rejects.toBeInstanceOf(FileFilterError);
    expect(mockOpen).not.toHaveBeenCalled();
  });
});
