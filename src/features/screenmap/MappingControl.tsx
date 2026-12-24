import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Square, Waypoints } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { toast } from "../../components/ui/toast";
import { qError } from "../../lib/query";
import { invoke } from "../../lib/tauri";
import { refreshDeviceSessions, sessionOf, useDeviceSessions } from "../../queries/deviceSessions";
import { updateRecording } from "../../queries/screenmap";
import { useTraffic } from "../../store/traffic";

export function MappingControl({ compact = false }: { compact?: boolean }) {
  const serial = useTraffic((s) => s.targetSerial);
  const avd = useTraffic((s) => s.targetAvd);
  const inMap = useTraffic((s) => s.activeView === "screenmap");
  const client = useQueryClient();
  const sessions = useDeviceSessions();
  const mapped = sessions.find((s) => s.mapping);
  const capturing = sessions.filter((s) => s.capturing);
  const session = mapped ?? sessionOf(capturing, serial, avd) ?? capturing[0];
  const toggle = useMutation({
    mutationFn: (enabled: boolean) => invoke("screenmap_set_recording", { enabled, serial: session?.serial }),
    onSuccess: async (_, enabled) => {
      updateRecording(client, enabled);
      await refreshDeviceSessions();
    },
    onError: (error) => toast(qError(error) ?? "Could not change mapping", "danger"),
  });
  if (compact && (!mapped || inMap)) return null;
  const button = (
    <Button
      size="sm"
      variant={mapped ? "subtle" : "primary"}
      icon={mapped ? Square : Waypoints}
      disabled={!session || toggle.isPending}
      onClick={() => toggle.mutate(!mapped)}
      title={mapped && `Mapping ${mapped.device}`}
      className="shrink-0"
    >
      {mapped ? "Stop mapping" : "Start mapping"}
    </Button>
  );
  if (compact) return button;
  return (
    <div className="flex shrink-0 items-center gap-3 rounded-lg bg-surface px-4 py-2.5 text-[12px] ring-1 ring-line">
      <span className={mapped ? "font-medium text-accent" : "font-medium text-txt"}>{mapped ? "Mapping on" : "Mapping off"}</span>
      <span className="min-w-0 flex-1 text-muted">
        {mapped ? `Mapping ${mapped.device} until you stop mapping or end its capture.`
          : session ? `Record screens, screenshots and configured taps on ${session.device}.`
          : "Start capture to map a device. You can browse saved maps anytime."}
      </span>
      {button}
    </div>
  );
}
