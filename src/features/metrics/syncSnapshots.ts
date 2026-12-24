import { loadMetricSnapshots } from "../../lib/prefs";
import { invoke, isTauri } from "../../lib/tauri";

export function syncSnapshots(snapshots = loadMetricSnapshots()) {
  if (isTauri) {
    void invoke("agent_sync_snapshots", { list: JSON.stringify(snapshots) }).catch(() => {});
  }
}
