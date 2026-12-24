import { expect, it } from "vitest";
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

it("loads restore and synthetic checkout using only the resources shipped by Tauri", ({ onTestFinished }) => {
  const shell = resolve(import.meta.dirname, "../../src-tauri");
  const { bundle } = JSON.parse(readFileSync(join(shell, "tauri.conf.json"), "utf8"));
  const root = mkdtempSync(join(tmpdir(), "bh-bundle-"));
  onTestFinished(() => rmSync(root, { recursive: true, force: true }));
  mkdirSync(join(root, "lab-pilot"));
  for (const [source, target] of Object.entries(bundle.resources)) {
    if (!target.startsWith("lab-pilot/")) continue;
    expect(target).toMatch(/^lab-pilot\/(?:[\w-]+\.mjs|preview\.sh)$/);
    const file = resolve(shell, source);
    if (process.env.BEHOLDER_TEST_APP) {
      const shipped = join(process.env.BEHOLDER_TEST_APP, "Contents/Resources", target);
      expect(readFileSync(shipped), target).toEqual(readFileSync(file));
    }
    copyFileSync(file, join(root, target));
  }
  const result = execFileSync(process.execPath, ["lab-pilot/states.mjs", "inspect", root], {
    cwd: root,
    env: { BEHOLDER_ENGINE: process.execPath },
    encoding: "utf8",
  });
  expect(JSON.parse(result)).toMatchObject({ drafts: [], issues: [expect.stringContaining("checkout run folder")] });
  execFileSync(process.execPath, ["--input-type=module", "-e", "import './lab-pilot/preview.mjs'"], { cwd: root, env: {} });
});
