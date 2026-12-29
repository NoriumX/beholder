import { loadMetricSnapshots, saveMetricSnapshots } from "../../lib/prefs";
import { invoke, isTauri } from "../../lib/tauri";
import type { MetricSnapshot } from "./snapshots";

export function syncSnapshots(snapshots = loadMetricSnapshots()) {
  if (isTauri) {
    return invoke("agent_sync_snapshots", { list: JSON.stringify(snapshots) }).then(() => true, () => false);
  }
  return Promise.resolve(true);
}

export function persistSnapshots(list: MetricSnapshot[]) {
  saveMetricSnapshots(list);
  window.dispatchEvent(new Event("metrics-snapshots-changed"));
  return syncSnapshots(list);
}
