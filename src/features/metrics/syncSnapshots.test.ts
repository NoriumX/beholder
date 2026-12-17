import { expect, it, vi } from "vitest";
import { invoke } from "../../lib/tauri";
import { syncSnapshots } from "./syncSnapshots";

vi.mock("../../lib/prefs", () => ({ loadMetricSnapshots: () => [{ id: "saved" }] }));
vi.mock("../../lib/tauri", () => ({ isTauri: true, invoke: vi.fn().mockResolvedValue(null) }));

it("publishes saved snapshots on startup and clears the bridge after the last deletion", () => {
  syncSnapshots();
  expect(invoke).toHaveBeenCalledWith("agent_sync_snapshots", { list: '[{"id":"saved"}]' });
  syncSnapshots([]);
  expect(invoke).toHaveBeenLastCalledWith("agent_sync_snapshots", { list: "[]" });
});
