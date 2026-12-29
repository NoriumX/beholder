import { describe, expect, it } from "vitest";
import { demoReport } from "./demoReport";
import { issues, selectReading } from "./insights";

const finding = demoReport.findings[0];
const report = { ...demoReport, app: null, network: { ...demoReport.network, failed: 0, failures: [], assets: [] }, findings: [] };

describe("session diagnostics", () => {
  it("ranks app failures and failing endpoints before savings, without changing the report", () => {
    const failed = { ...finding, kind: "failing", title: "Repeated failure", avoidable_bytes: 0, avoidable_requests: 0 };
    const findings = [finding, failed];
    const rows = issues({ ...report, app: { ...demoReport.app!, crashes: 1, js_errors: 0, memory: null }, findings }, 500);
    expect(rows.map(r => r.name)).toEqual(["Crashes", failed.title, finding.title]);
    expect(findings[0]).toBe(finding);
  });

  it("does not turn an unsampled or pending request into a failure", () => {
    expect(issues({ ...report, network: { ...report.network, latency: null, pending: 1 } }, 500)).toEqual([]);
    expect(issues(report, 500)).toEqual([]);
    expect(issues(report, 150)[0].value).toBe("208 ms");
  });

  it("does not attach whole-session findings or memory trends to a single visit", () => {
    const rows = issues({ ...demoReport, ranges: [[100, 400]] }, 500);
    expect(rows.some(r => r.name === finding.title)).toBe(false);
    expect(rows.some(r => r.name === "Memory growth")).toBe(false);
    expect(rows.some(r => r.name === "Failed requests" || r.name.includes("GET "))).toBe(true);
  });

  it("links a failed endpoint only when the sampled request is known to have failed", () => {
    const endpoint = { ...demoReport.network.slowest[0], count: 2, failed: 1 };
    const failures = (failed: number) => issues({
      ...report, network: { ...report.network, failed, slowest: [{ ...endpoint, failed }] },
    }, 500)[0];
    expect(failures(1).ids).toEqual([]);
    expect(failures(2).ids).toEqual([endpoint.slowest_id]);
    expect(failures(2).facts).toContainEqual([endpoint.method + " " + endpoint.path, "2 of 2"]);
  });

  it("refreshes selected evidence by identity instead of row position and drops stale details", () => {
    const rows = issues({ ...report, findings: [finding, demoReport.findings[1]] }, 500);
    const updated = { ...rows[1], value: "updated" };
    expect(selectReading([updated, rows[0]], rows[1].id)).toBe(updated);
    expect(selectReading(rows, "missing")).toBeUndefined();
    expect(selectReading(rows, null)).toBeUndefined();
    expect(selectReading(rows, undefined)).toBe(rows[0]);
  });
});
