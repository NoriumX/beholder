import { queryClient } from "../../lib/query";
import { updateRecording } from "../../queries/screenmap";
import { invoke } from "../../lib/tauri";
import { loadBodyCapMb } from "../../lib/prefs";
import { useTraffic } from "../../store/traffic";

export async function startCapture(serial: string, command = "capture_start"): Promise<void> {
  const { targetSerial, targetKind, targetPackage } = useTraffic.getState();
  const port = await invoke<number>(command, {
    serial,
    bodyCap: Math.round(loadBodyCapMb() * 1024 * 1024),
    package: serial === targetSerial && targetKind === "device" ? targetPackage : null,
  });
  updateRecording(queryClient, false);
  useTraffic.getState().setCapture(true, port);
}

export async function stopCapture(): Promise<void> {
  await invoke("capture_stop");
  updateRecording(queryClient, false);
  useTraffic.getState().setCapture(false);
}
