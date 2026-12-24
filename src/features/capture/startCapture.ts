import { invoke } from "../../lib/tauri";
import { loadBodyCapMb } from "../../lib/prefs";
import { refreshDeviceSessions } from "../../queries/deviceSessions";
import { useTraffic } from "../../store/traffic";

export async function startCapture(serial: string, command = "capture_start"): Promise<number> {
  const { targetSerial, targetKind, targetPackage } = useTraffic.getState();
  try {
    return await invoke<number>(command, {
      serial,
      bodyCap: Math.round(loadBodyCapMb() * 1024 * 1024),
      package: serial === targetSerial && targetKind === "device" ? targetPackage : null,
    });
  } finally {
    await refreshDeviceSessions();
  }
}

export async function stopCapture(serial?: string): Promise<void> {
  try {
    await invoke("capture_stop", { serial: serial ?? null });
  } finally {
    await refreshDeviceSessions();
  }
}
