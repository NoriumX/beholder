import { expect, it } from "vitest";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { reports, selection, run } from "./regression.mjs";

const result = { attempts: [10,20,30,40], overlaps: [3,5], apk: "a".repeat(64), bundle: "b".repeat(64), private: "secret" };
it("exports only complete verified attempts and never includes operator data", () => {
  const { json, junit, html } = reports(result);
  expect(JSON.parse(json).attempts).toEqual(result.attempts);
  expect(junit.match(/<testcase /g)).toHaveLength(4);
  expect(html).toContain("Round 2");
  expect(json + junit + html).not.toContain("secret");
  expect(() => reports({ ...result, attempts: [1] })).toThrow();
  expect(() => reports({ ...result, overlaps: [0,3] })).toThrow();
  expect(reports(null).junit).toContain("<failure");
});
it("selects affected pairs once and falls back to the full set for unmapped paths", () => {
  const pairs = [{ paths: ["src/items/"] }, { paths: ["src/pay/"] }];
  expect(selection(pairs, ["src/items/a","src/items/b"])).toEqual([pairs[0]]);
  expect(selection(pairs, ["src/items/a","foo"])).toEqual(pairs);
  expect(selection(pairs, [])).toEqual(pairs);
});

it("runs only the selected pairs and rejects a stale or ambiguous result", () => {
  const pair = ["catalog/left.toml#preview","catalog/right.toml#preview"];
  const line = "BEHOLDER_RESULT " + JSON.stringify(result);
  for (const [status, stdout, expected] of [[0,line,0],[0,line+"\n"+line,1],[0,"",1],[1,line,1]]) {
    const directory = mkdtempSync(join(tmpdir(), "lab-report-"));
    try {
      const exit = run([{pair,paths:["src/"]}], directory, ["src/app.ts"], "binary", (binary,args) => {
        expect([binary,...args]).toEqual(["binary","--lab-regression",...pair]);
        return {status,stdout};
      });
      expect(exit).toBe(expected);
      const data = readFileSync(join(directory,"pair-1.json"),"utf8");
      expect(JSON.parse(data).verified).toBe(!expected);
      expect(data).not.toContain("secret");
      let started = false;
      expect(() => run([{pair}], directory, [], "binary", () => { started = true; })).toThrow();
      expect(started).toBe(false);
    } finally {
      rmSync(directory,{recursive:true});
    }
  }
});
