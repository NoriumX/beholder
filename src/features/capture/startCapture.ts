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

function capturingElsewhere(avdName: string): boolean {
  const sessions = queryClient.getQueryData<DeviceSession[]>(deviceSessionsKey) ?? [];
  return sessions.some((s) => s.capturing && s.device !== avdName);
}

export function openEmulator(avdName: string, createdNew: boolean): void {
  const traffic = useTraffic.getState();
  if (!capturingElsewhere(avdName)) {
    traffic.setAllDevices(false);
    traffic.setTarget(null, avdName, "emulator");
  }
  traffic.setOnboarding({ avdName, createdNew });
}

export async function captureOpened(serial: string, avdName: string): Promise<number | null> {
  return capturingElsewhere(avdName) ? null : startCapture(serial);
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

type Captured = Pick<DeviceTab, "serial" | "session">;

export async function stopTab({ serial, session }: Captured): Promise<void> {
  if (!session) return;
  await stopCapture(session.serial);
  if (serial == null) useTraffic.getState().setTarget(null, null, "emulator");
  else if (serial !== session.serial) await invoke("clear_stale_proxies");
}

export async function restartTab(tab: Captured): Promise<void> {
  const { serial, session } = tab;
  if (!serial || !session) return;
  if (serial === session.serial) {
    await startCapture(serial, "capture_restart");
    return;
  }
  await stopTab(tab);
  await startCapture(serial);
}
