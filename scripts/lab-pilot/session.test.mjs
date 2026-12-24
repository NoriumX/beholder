import { mkdtempSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, it, vi } from "vitest";
import { renderReview } from "../../src/features/lab/runComparison";
import { session } from "./session.mjs";

const decision = { verdict: "pass", confirmed: 1, skipped: 0, reason: "Checked" };
const html = renderReview({ name: "Synthetic", builds: ["one", "two"], steps: [], masks: [], decisions: [decision, decision] });

it("serves only one immutable comparison with temporary local access", async () => {
  const dir = mkdtempSync(join(tmpdir(), "lab-review-"));
  const file = join(dir, "report.html");
  let review;
  try {
    writeFileSync(file, "Other file");
    await expect(session(file)).rejects.toThrow(/comparison/);
    writeFileSync(file, html);
    symlinkSync(file, file + ".html");
    await expect(session(file + ".html")).rejects.toThrow();
    await expect(session(file, 61)).rejects.toThrow(/minutes/);
    review = await session(file, 1);
    const { url, password, expires, revoke } = review;
    expect(url).toMatch(/^http:\/\/127\.0\.0\.1:\d+\/$/);
    expect(url).not.toContain(password);
    writeFileSync(file, "Unreviewed change");
    const headers = { Authorization: "Basic " + Buffer.from("review:" + password).toString("base64") };
    expect((await fetch(url)).status).toBe(401);
    expect((await fetch(url, { headers: { Authorization: "Basic wrong" } })).status).toBe(401);
    expect((await fetch(url + "report.html", { headers })).status).toBe(404);
    expect((await fetch(url, { headers, method: "POST" })).status).toBe(404);
    expect((await fetch(url, { headers: { ...headers, Origin: "null" } })).status).toBe(404);
    const response = await fetch(url, { headers });
    expect(response.headers.get("cache-control")).toContain("no-store");
    expect(response.headers.get("content-security-policy")).toContain("sandbox");
    expect(await response.text()).toBe(html);
    vi.spyOn(Date, "now").mockReturnValue(expires);
    expect((await fetch(url, { headers })).status).toBe(410);
    vi.restoreAllMocks();
    revoke();
    await expect(fetch(url, { headers })).rejects.toThrow();
  } finally {
    vi.restoreAllMocks();
    review?.revoke();
    rmSync(dir, { recursive: true, force: true });
  }
});
