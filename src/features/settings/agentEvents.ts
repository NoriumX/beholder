import { emit, type listen } from "@tauri-apps/api/event";
import type { ReportRequest } from "../lab/agentReports";
import type { MetricRequest } from "../metrics/agentReports";

type DesktopRequest = (ReportRequest & { area: "lab" }) | (MetricRequest & { area: "metrics" });
import { toast } from "../../components/ui/toast";
import { queryClient } from "../../lib/query";
import { refreshDeviceSessions } from "../../queries/deviceSessions";
import { useConsole } from "../../store/console";
import { useTraffic } from "../../store/traffic";
import { useRoutes } from "../routes/store";

interface Capture {
  serial: string;
  emulator: boolean;
  package: string | null;
  port: number | null;
}

export function updateAgentCapture(event: Capture) {
  const state = useTraffic.getState();
  if (event.port != null) {
    const name = state.targetSerial === event.serial ? state.targetName : null;
    state.setTarget(event.serial, name, event.emulator ? "emulator" : "device");
    state.setPackage(event.serial, event.package);
  }
  void refreshDeviceSessions();
}

export function listenAgentEvents(on: typeof listen) {
  return Promise.all([
    on<Capture>("agent-capture", ({ payload }) => updateAgentCapture(payload)),
    on<{ serial: string; running: boolean }>("agent-console", ({ payload }) => {
      useConsole.getState().follow(payload.serial, payload.running);
    }),
    on<{ key: string; enabled: boolean }>("agent-route", ({ payload }) => {
      useRoutes.getState().acceptChange(payload.key, payload.enabled);
      void queryClient.invalidateQueries({ queryKey: ["routes"] });
    }),
    on<DesktopRequest>("agent-report", async ({ payload }) => {
      if (payload.area === "metrics") {
        const { respondToMetrics } = await import("../metrics/agentReports");
        await respondToMetrics(payload);
      } else if (payload.area === "lab") {
        const { respondToReport } = await import("../lab/agentReports");
        await respondToReport(payload);
      }
    }).then(async (stop) => {
      await emit("agent-report-ready");
      return stop;
    }),
    on<string>("agent-changed", ({ payload }) => {
      void queryClient.invalidateQueries({ queryKey: [payload] });
    }),
    on<{ serial: string; pkg: string; db: string }>("agent-db-applied", ({ payload }) => {
      const { serial, pkg, db } = payload;
      toast(`Agent updated ${db} for ${pkg} on ${serial}. Pull again to refresh.`);
      void queryClient.invalidateQueries({ queryKey: ["app-databases", serial, pkg] });
    }),
  ]);
}
