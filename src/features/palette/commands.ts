import type { ComponentType } from "react";
import {
  ArrowLeftRight,
  Bot,
  Database,
  FileCode2,
  Gauge,
  Keyboard,
  MonitorSmartphone,
  Package,
  Pin,
  Plug,
  Replace,
  Route,
  Share2,
  ShieldOff,
  RouteOff,
  Search,
  Settings,
  SquareTerminal,
  Trash2,
  Waves,
  Waypoints,
  FlaskConical,
  LayoutGrid,
  ListTree,
  Smartphone,
} from "lucide-react";
import { clearTraffic } from "../capture/clearTraffic";
import { useTraffic, type View } from "../../store/traffic";
import { useShortcuts } from "../shortcuts/store";
import { useRoutes } from "../routes/store";
import { useConnect } from "../routes/connectStore";
import { useDeviceWizard } from "../devices/store";
import { useLabSession, useLabSetup } from "../lab/setupStore";
import { toast } from "../../components/ui/toast";
import { fuzzyScore } from "./fuzzy";

export type PaletteSection = "Navigate" | "Actions";

export type PaletteIcon = ComponentType<{ size?: number; className?: string }>;

export interface PaletteCommand {
  id: string;
  label: string;
  section: PaletteSection;
  shortcut?: string;
  icon: PaletteIcon;
  run: () => void;
}

export interface PaletteHandlers {
  toggleFollow: () => void;
  focusSearch: () => void;
}

const VIEW_COMMANDS: { view: View; label: string; icon: PaletteIcon; shortcut?: string }[] = [
  { view: "requests", label: "Go to Requests", icon: ArrowLeftRight, shortcut: "1" },
  { view: "websockets", label: "Go to WebSockets", icon: Waves, shortcut: "2" },
  { view: "metrics", label: "Go to Metrics", icon: Gauge, shortcut: "3" },
  { view: "mocks", label: "Go to Mocks", icon: Replace },
  { view: "routes", label: "Go to Routes", icon: Route, shortcut: "4" },
  { view: "hosts", label: "Go to Hosts", icon: ShieldOff },
  { view: "emulators", label: "Go to Emulators", icon: MonitorSmartphone, shortcut: "5" },
  { view: "apks", label: "Go to APKs", icon: Package, shortcut: "6" },
  { view: "database", label: "Go to Databases", icon: Database, shortcut: "7" },
  { view: "console", label: "Go to Console", icon: SquareTerminal, shortcut: "8" },
  { view: "screenmap", label: "Go to Screen map", icon: Waypoints, shortcut: "9" },
  { view: "lab", label: "Go to Lab", icon: FlaskConical },
  { view: "uitree", label: "Go to UI tree", icon: ListTree },
];

export const PALETTE_SECTIONS: PaletteSection[] = ["Navigate", "Actions"];

export function buildPaletteCommands(handlers: PaletteHandlers): PaletteCommand[] {
  const navigate: PaletteCommand[] = VIEW_COMMANDS.map(({ view, label, icon, shortcut }) => ({
    id: `go-to-${view}`,
    label,
    section: "Navigate",
    shortcut,
    icon,
    run: () => useTraffic.getState().setActiveView(view),
  }));
  const actions: PaletteCommand[] = [
    {
      id: "open-settings",
      label: "Open Settings",
      section: "Actions",
      icon: Settings,
      run: () => useTraffic.getState().setSettingsOpen(true),
    },
    {
      id: "keyboard-shortcuts",
      label: "Keyboard Shortcuts",
      section: "Actions",
      shortcut: "?",
      icon: Keyboard,
      run: () => useShortcuts.getState().setOpen(true),
    },
    {
      id: "copy-mcp-config",
      label: "Copy MCP Config",
      section: "Actions",
      icon: Bot,
      run: () => {
        import("../../lib/tauri")
          .then(({ invoke }) => invoke<string>("agent_mcp_config"))
          .then((snippet) => navigator.clipboard.writeText(snippet))
          .then(() => toast("MCP config copied to clipboard"))
          .catch(() => toast("Clipboard unavailable", "danger"));
      },
    },
    {
      id: "reveal-config",
      label: "Reveal config.toml",
      section: "Actions",
      icon: FileCode2,
      run: () => {
        import("../../lib/tauri")
          .then(({ invoke }) => invoke("reveal_config"))
          .catch(() => {});
      },
    },
    {
      id: "toggle-follow",
      label: "Toggle Follow",
      section: "Actions",
      icon: Pin,
      run: handlers.toggleFollow,
    },
    {
      id: "clear-requests",
      label: "Clear Requests",
      section: "Actions",
      icon: Trash2,
      run: clearTraffic,
    },
    {
      id: "connect-services",
      label: "Connect services",
      section: "Actions",
      icon: Plug,
      run: () => {
        useTraffic.getState().setSettingsOpen(false);
        useTraffic.getState().setActiveView("routes");
        useConnect.getState().open();
      },
    },
    {
      id: "join-shared",
      label: "Join shared environment",
      section: "Actions",
      icon: Share2,
      run: () => {
        useTraffic.getState().setSettingsOpen(false);
        useTraffic.getState().setActiveView("routes");
        useConnect.getState().openTeammate();
      },
    },
    {
      id: "lab-canvas",
      label: "Watch the devices in Lab",
      section: "Actions",
      icon: LayoutGrid,
      run: () => {
        useTraffic.getState().setSettingsOpen(false);
        useTraffic.getState().setActiveView("lab");
        useLabSession.getState().show("canvas");
      },
    },
    {
      id: "lab-setup",
      label: "Set up Lab",
      section: "Actions",
      icon: FlaskConical,
      run: () => {
        useTraffic.getState().setSettingsOpen(false);
        useTraffic.getState().setActiveView("lab");
        useLabSetup.getState().show();
      },
    },
    {
      id: "device-setup",
      label: "Device setup",
      section: "Actions",
      icon: Smartphone,
      run: () => {
        const { targetKind, targetSerial } = useTraffic.getState();
        if (targetKind === "device" && targetSerial) {
          useDeviceWizard.getState().open(targetSerial);
        } else {
          toast("Select a physical device as target first", "danger");
        }
      },
    },
    {
      id: "disable-all-routes",
      label: "Disable all routes",
      section: "Actions",
      icon: RouteOff,
      run: () => useRoutes.getState().disableAll(),
    },
    {
      id: "focus-search",
      label: "Focus Search",
      section: "Actions",
      shortcut: "F",
      icon: Search,
      run: handlers.focusSearch,
    },
  ];
  return [...navigate, ...actions];
}

function orderCommands(commands: PaletteCommand[], recent: string[]): PaletteCommand[] {
  return PALETTE_SECTIONS.flatMap((section) => {
    const inSection = commands.filter((c) => c.section === section);
    const recentInSection = recent
      .map((id) => inSection.find((c) => c.id === id))
      .filter((c): c is PaletteCommand => c !== undefined);
    const rest = inSection.filter((c) => !recent.includes(c.id));
    return [...recentInSection, ...rest];
  });
}

export function searchCommands(
  commands: PaletteCommand[],
  query: string,
  recent: string[] = [],
): PaletteCommand[] {
  const q = query.trim();
  if (q.length === 0) return orderCommands(commands, recent);
  const scored: { cmd: PaletteCommand; i: number; score: number }[] = [];
  for (let i = 0; i < commands.length; i++) {
    const score = fuzzyScore(q, commands[i].label);
    if (score !== null) scored.push({ cmd: commands[i], i, score });
  }
  scored.sort((a, b) => b.score - a.score || a.i - b.i);
  return scored.map((s) => s.cmd);
}
