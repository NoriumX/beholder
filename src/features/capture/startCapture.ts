import { invoke } from "../../lib/tauri";
import { loadBodyCapMb } from "../../lib/prefs";
import { queryClient } from "../../lib/query";
import { deviceSessionsKey, refreshDeviceSessions, type DeviceSession } from "../../queries/deviceSessions";
import { useTraffic } from "../../store/traffic";
import { useDeviceWizard } from "../devices/store";
import type { DeviceTab } from "./deviceTabs";

export async function startCapture(serial: string, command: "capture_start" | "capture_restart" = "capture_start"): Promise<number> {
  const sessions = queryClient.getQueryData<DeviceSession[]>(deviceSessionsKey) ?? [];
  const running = command === "capture_restart" ? sessions.find((s) => s.serial === serial)?.package : null;
  try {
    return await invoke<number>(command, {
      serial,
      bodyCap: Math.round(loadBodyCapMb() * 1024 * 1024),
      package: running ?? useTraffic.getState().packages[serial] ?? null,
    });
  } finally {
    await refreshDeviceSessions();
  }
}

export async function captureTab({ serial, kind }: Pick<DeviceTab, "serial" | "kind">): Promise<void> {
  if (!serial) return;
  const setup = useDeviceWizard.getState();
  if (kind === "device" && !setup.seen.has(serial)) setup.open(serial);
  else await startCapture(serial);
}

export async function stopCapture(serial?: string): Promise<void> {
  try {
    await invoke("capture_stop", { serial: serial ?? null });
  } finally {
    await refreshDeviceSessions();
  }
}
