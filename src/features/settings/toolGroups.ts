import type { AgentToolInfo } from "./agentBridge";

type Module = {
  label: string;
  summary: string;
  warning?: string;
};

const modules: Record<string, Module> = {
  emulators: {
    label: "Emulators",
    summary: "Create, duplicate and launch virtual devices.",
  },
  capture: {
    label: "Network capture",
    summary: "Start or stop capture, set the proxy and install the certificate.",
  },
  metrics_write: {
    label: "Metrics sessions",
    summary: "Save captures and change the comparison baseline.",
  },
  metrics_delete: {
    label: "Delete Metrics sessions",
    summary: "Remove individual saved captures by ID.",
    warning: "Agents can permanently remove saved Metrics sessions. Allow deletion for all connected agents?",
  },
  console: {
    label: "Console",
    summary: "Start and stop Android log streams.",
  },
  lab_runs: {
    label: "Lab runs",
    summary: "Run or stop tests across multiple devices.",
    warning: "Test setup can clear app data. Allow all connected agents to start and stop runs?",
  },
  lab_act: {
    label: "Single Android actions",
    summary: "Allow a tap on an emulator and inspect its effects. Requires Lab runs.",
    warning: "Agents can tap controls in the selected app and pull local order snapshots. A tap can submit real data. Use a dedicated test emulator.",
  },
  lab_impact: {
    label: "Lab change impact",
    summary: "Map supplied relative paths and model retry behavior from a local source review.",
  },
  lab_reports: {
    label: "Lab reports",
    summary: "Share coverage totals, check outcomes and performance summaries using session case IDs.",
  },
  lab_plan: {
    label: "Lab planning",
    summary: "Share action names, states and parameters. Discover missing paths and validate drafts without saving.",
  },
  lab_propose: {
    label: "Lab proposals",
    summary: "Queue drafts for review, including automatic suggestions with Lab planning. A service repair needs local approval before Lab applies it and runs the case.",
  },
  lab_edit: {
    label: "Lab files",
    summary: "Create tests and edit data rows and suites.",
  },
  database: {
    label: "Database changes",
    summary: "Preview and apply row changes on a device.",
    warning: "Agents can insert, update or delete rows on the device. They can preview and apply changes without further approval.",
  },
  apks: {
    label: "APK installation",
    summary: "Install or update apps from downloaded APKs.",
  },
  routes: {
    label: "Local routes",
    summary: "Turn existing request redirects on or off and read route files again.",
  },
  mocks: {
    label: "Mocks",
    summary: "Answer matching requests with fixed data in place of the real service.",
    warning: "Agents can make the app show data that the real service did not send. Allow all connected agents to add, turn on or off and remove mocks?",
  },
  hosts: {
    label: "Host rules",
    summary: "Enable or disable existing block and bypass rules.",
  },
  doctor: {
    label: "Doctor",
    summary: "Run host and device diagnostics without applying fixes.",
  },
};

export type AccessFilter = "all" | "allowed" | "locked";

export type ToolGroup = Module & {
  permission: string | null;
  tools: AgentToolInfo[];
  total: number;
  allowed: boolean;
};

export function groupTools(tools: AgentToolInfo[], permissions: string[]): ToolGroup[] {
  const byPermission = new Map<string | null, AgentToolInfo[]>();
  for (const tool of tools) {
    const group = byPermission.get(tool.permission);
    if (group) group.push(tool);
    else byPermission.set(tool.permission, [tool]);
  }
  const order = new Set([null, ...Object.keys(modules), ...byPermission.keys()]);
  const groups: ToolGroup[] = [];
  for (const permission of order) {
    const entries = byPermission.get(permission);
    if (!entries) continue;
    const info = permission === null
      ? { label: "Included with the bridge", summary: "Inspect devices, traffic, logs, screens, Lab and database snapshots." }
      : modules[permission] ?? { label: permission, summary: "Expand to review these tools." };
    groups.push({
      ...info,
      permission,
      tools: entries,
      total: entries.length,
      allowed: permission === null || permissions.includes(permission),
    });
  }
  return groups;
}

export function matchingGroups(groups: ToolGroup[], filter: string, access: AccessFilter): ToolGroup[] {
  const query = filter.trim().toLowerCase();
  return groups.flatMap((group) => {
    if (access !== "all" && (!group.permission || group.allowed !== (access === "allowed"))) return [];
    if (!query || group.label.toLowerCase().includes(query) || group.permission?.includes(query)) {
      return [group];
    }
    const tools = group.tools.filter((tool) =>
      tool.name.toLowerCase().includes(query) ||
      (!query.includes("_") && tool.description.toLowerCase().includes(query)),
    );
    if (tools.length) return [{ ...group, tools }];
    if (group.permission && group.summary.toLowerCase().includes(query)) return [group];
    return [];
  });
}
