import { describe, expect, it } from "vitest";
import type { AgentToolInfo } from "./agentBridge";
import { groupTools, matchingGroups } from "./toolGroups";

const tools: AgentToolInfo[] = [
  { name: "beholder_lab_run", permission: "lab_runs", description: "Start a suite" },
  { name: "beholder_lab_create_test", permission: "lab_edit", description: "Create tests" },
  { name: "beholder_db_query", permission: null, description: "Query a snapshot" },
  { name: "beholder_db_preview", permission: "database", description: "Review changes" },
  { name: "beholder_db_apply", permission: "database", description: "Apply row changes" },
  { name: "beholder_requests", permission: null, description: "Inspect traffic" },
];
const groups = groupTools(tools, ["lab_runs"]);

describe("agent permissions", () => {
  it("shows every tool once and separates base access from granted controls", () => {
    expect(groups.flatMap((group) => group.tools).sort(byName)).toEqual([...tools].sort(byName));
    expect(groups.filter((group) => group.permission === null)[0].tools).toEqual([tools[2], tools[5]]);
    expect(groups.find((group) => group.permission === "database")?.tools).toEqual(tools.slice(3, 5));
  });

  it("filters permissions independently of included tools", () => {
    expect(matchingGroups(groups, "", "allowed").map((g) => g.permission)).toEqual(["lab_runs"]);
    expect(matchingGroups(groups, "lab", "locked").map((g) => g.permission)).toEqual(["lab_edit"]);
    expect(matchingGroups(groups, "query", "locked")).toEqual([]);
  });

  it("searches names, scopes and tool descriptions without hiding sibling controls on reset", () => {
    expect(matchingGroups(groups, "  DB_Apply ", "all")[0].tools).toEqual([tools[4]]);
    expect(matchingGroups(groups, "snapshot", "all")[0].tools).toEqual([tools[2]]);
    expect(matchingGroups(groups, "database", "all").find((g) => g.permission === "database")?.tools).toHaveLength(2);
    expect(matchingGroups(groups, "lab_edit", "all")[0].permission).toBe("lab_edit");
    expect(matchingGroups(groups, "", "all")).toEqual(groups);
    expect(matchingGroups(groups, "nothing", "all")).toEqual([]);
  });

  it("keeps module totals visible and omits cross-references from tool name searches", () => {
    const links = { name: "beholder_lab", description: "Call beholder_db_query for details", permission: null };
    const result = matchingGroups(groupTools([...tools, links], []), "beholder_db_", "all");
    expect(result.flatMap((group) => group.tools.map((tool) => tool.name))).toEqual([
      "beholder_db_query", "beholder_db_preview", "beholder_db_apply",
    ]);
    const [match] = matchingGroups(groups, "beholder_db_apply", "all");
    expect(match.tools).toHaveLength(1);
    expect(match.total).toBe(2);
  });

  it("warns about real input and local order snapshots separately from Lab runs", () => {
    const tool = { name: "beholder_act", description: "Tap", permission: "lab_act" };
    const [group] = groupTools([tool], ["lab_runs"]);
    expect(group.allowed).toBe(false);
    expect(group.warning).toContain("submit real data");
    expect(group.summary).toContain("Requires Lab runs");
  });

  it("does not silently drop tools with new permissions", () => {
    const tool = { name: "beholder_export", description: "Export requests", permission: "exports" };
    expect(groupTools([tool], [])[0]).toMatchObject({ permission: "exports", allowed: false, tools: [tool] });
  });
});

function byName(a: AgentToolInfo, b: AgentToolInfo) {
  return a.name.localeCompare(b.name);
}
