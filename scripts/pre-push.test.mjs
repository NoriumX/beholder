import { execFileSync, spawnSync } from "node:child_process";
import { chmodSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { afterEach, beforeEach, expect, it } from "vitest";

const env = Object.fromEntries(Object.entries(process.env).filter(([key]) => !key.startsWith("GIT_")));
const hook = resolve(".githooks/pre-push");
let dir;
let base;
const zero = "0".repeat(40);

function git(...args) {
  return execFileSync("git", args, { cwd: dir, env, encoding: "utf8" }).trim();
}

function commit(file) {
  writeFileSync(join(dir, file), "change");
  git("add", "--", file);
  git("-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "-qm", "fixture");
  return git("rev-parse", "HEAD");
}

function push(sha, remote = "refs/heads/main", old = base, fail = "") {
  const result = spawnSync(hook, [], {
    cwd: dir,
    input: `refs/heads/feature ${sha} ${remote} ${old}\nrefs/tags/v1.0.0 ${sha} refs/tags/v1.0.0 ${zero}\n`,
    env: { ...env, PATH: `${dir}:${process.env.PATH}`, FAIL: fail },
    encoding: "utf8",
  });
  if (result.error) throw result.error;
  return { status: result.status, commands: result.stdout.trim().split("\n").filter(Boolean) };
}

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "beholder-hook-"));
  git("init", "-q");
  git("config", "core.hooksPath", ".unused");
  for (const program of ["npm", "cargo"]) {
    const path = join(dir, program);
    writeFileSync(path, `#!/bin/sh\necho "${program} $*"\n[ "$*" != "$FAIL" ]\n`);
    chmodSync(path, 0o755);
  }
  base = commit("README.md");
});

afterEach(() => rmSync(dir, { recursive: true, force: true }));

it("keeps the Tauri frontend build limited to bundling", () => {
  const pkg = JSON.parse(readFileSync("package.json", "utf8"));
  expect(pkg.scripts.build).toBe("vite build");
  expect(pkg.scripts.check).toContain("tsc");
});

it("ignores topic branches, tags and documentation-only changes", () => {
  const docs = commit("GUIDE.md");
  expect(push(docs)).toEqual({ status: 0, commands: [] });
  expect(push(commit("Cargo.toml"), "refs/heads/topic")).toEqual({ status: 0, commands: [] });
});

it("checks only the affected code and stops on the first failure", () => {
  const web = commit("index.html");
  expect(push(web).commands).toEqual(["npm run check", "npm run lint", "npm test"]);
  expect(push(web, undefined, zero).status).toBe(0);
  expect(push(web, undefined, base, "run lint")).toEqual({ status: 1, commands: ["npm run check", "npm run lint"] });
  const rust = commit("Cargo.toml");
  const cargo = ["cargo check --workspace --locked", "cargo test --workspace --locked"];
  expect(push(rust, undefined, web).commands).toEqual(cargo);
  expect(push(rust).commands).toEqual(["npm run check", "npm run lint", "npm test", ...cargo]);
});

it("blocks deleting or rewriting main and checking the wrong tree", () => {
  const head = commit("index.html");
  expect(push(zero).status).not.toBe(0);
  expect(push(base, undefined, head).status).not.toBe(0);
  const next = commit("Cargo.toml");
  expect(push(head).status).not.toBe(0);
  writeFileSync(join(dir, "index.html"), "dirty");
  expect(push(next).status).not.toBe(0);
});
