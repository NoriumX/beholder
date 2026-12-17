import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Square, Waypoints } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { toast } from "../../components/ui/toast";
import { qError } from "../../lib/query";
import { invoke } from "../../lib/tauri";
import { updateRecording, useRecording } from "../../queries/screenmap";
import { useTraffic } from "../../store/traffic";

export function MappingControl({ compact = false }: { compact?: boolean }) {
  const port = useTraffic((s) => s.captureOn ? s.capturePort : null);
  const inMap = useTraffic((s) => s.activeView === "screenmap");
  const client = useQueryClient();
  const recording = useRecording();
  const active = recording.data === true && port != null;
  const toggle = useMutation({
    mutationFn: (enabled: boolean) => invoke("screenmap_set_recording", { enabled, port }),
    onSuccess: (_, enabled) => updateRecording(client, enabled),
    onError: (error) => toast(qError(error) ?? "Could not change mapping", "danger"),
  });
  if (compact && (!active || inMap)) return null;
  const button = (
    <Button
      size="sm"
      variant={active ? "subtle" : "primary"}
      icon={active ? Square : Waypoints}
      disabled={port == null || toggle.isPending || recording.isPending}
      onClick={() => toggle.mutate(!active)}
      className="shrink-0"
    >
      {active ? "Stop mapping" : "Start mapping"}
    </Button>
  );
  if (compact) return button;
  return (
    <div className="flex shrink-0 items-center gap-3 rounded-lg bg-surface px-4 py-2.5 text-[12px] ring-1 ring-line">
      <span className={active ? "font-medium text-accent" : "font-medium text-txt"}>{active ? "Mapping on" : "Mapping off"}</span>
      <span className="min-w-0 flex-1 text-muted">
        {active ? "Mapping the captured device until you stop mapping or end capture."
          : port == null ? "Start capture to map a device. You can browse saved maps anytime."
          : "Record screens, screenshots and configured taps for this capture."}
      </span>
      {button}
    </div>
  );
}
