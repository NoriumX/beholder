import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { isDeepStrictEqual } from "node:util";

const pkg = "dev.beholder.probe";
const path = (value) => fileURLToPath(new URL(value, import.meta.url));
const plans = ["cart-reset", "cart-pilot"];

export function pilot(env, exec = execFileSync, log = console.log) {
  const { BEHOLDER_SERIAL: serial, BEHOLDER_APK_SHA256: digest } = env;
  if (!/^emulator-[0-9]+$/.test(serial ?? "") || !/^[0-9a-f]{64}$/.test(digest ?? "")) {
    throw new Error("Specify BEHOLDER_SERIAL and the trusted BEHOLDER_APK_SHA256 for a disposable test fixture");
  }
  const adb = (...args) => exec("adb", ["-s", serial, ...args], { encoding: "utf8", timeout: 15000 }).trim();
  function verify() {
    const installed = adb("shell", "pm", "path", pkg);
    const match = installed.match(/^package:(\/data\/app\/[a-zA-Z0-9_.=~+/-]+\/base\.apk)$/);
    if (!match || adb("shell", "sha256sum", match[1]).split(/\s+/)[0] !== digest) {
      throw new Error("The installed synthetic fixture does not match the trusted build");
    }
  }
  function engine(args, input) {
    const out = exec(env.BEHOLDER_ENGINE ?? "target/debug/bh-engine", args, {
      encoding: "utf8", timeout: 65000, input, stdio: ["pipe", "pipe", "pipe"],
    });
    return out.trim().split("\n").map((line) => JSON.parse(line));
  }
  const selection = env.BEHOLDER_PILOT_SCOPE ?? "cart";
  if (!["reset", "cart"].includes(selection)) throw new Error("Select reset or cart.");
  for (const file of selection === "reset" ? plans.slice(0, 1) : plans) {
    verify();
    const live = engine(["live", path(`./${file}.yaml`), "--serial", serial, "--app", pkg]);
    verify();
    const [run, decision] = live;
    const trace = run?.trace;
    if (live.length !== 2 || run?.diagnostic != null || trace?.version !== 1 || trace.complete !== true ||
        !Array.isArray(trace.attempts) || (file === "cart-pilot" && trace.attempts.length !== 1) ||
        trace.attempts.length > 1 || trace.attempts.some((a) => a.ack !== "confirmed" ||
          a.action?.tap !== (file === "cart-reset" ? "one" : "two"))) {
      throw new Error("Invalid live evidence for the synthetic pilot");
    }
    const replay = engine(["replay", "-"], JSON.stringify(trace));
    if (decision?.verdict !== "pass" || replay.length !== 1 || !isDeepStrictEqual(decision, replay[0])) {
      throw new Error("Live decision did not pass or offline replay disagreed");
    }
    log(JSON.stringify({ file, serial, apk: digest, decision }));
  }
}

export function runSelection(env, exec = execFileSync, log = console.log) {
  const scope = env.BEHOLDER_PILOT_SCOPE ?? "cart";
  const revision = env.GITHUB_SHA ?? env.BEHOLDER_REVISION;
  const commit = /^(?:[a-f0-9]{40}|[a-f0-9]{64})$/.test(revision ?? "") ? revision : null;
  const apk = /^[a-f0-9]{64}$/.test(env.BEHOLDER_APK_SHA256 ?? "") ? env.BEHOLDER_APK_SHA256 : null;
  const cases = plans.map((file, i) => ({
    file, expected: "pass", selected: scope === "cart" || (scope === "reset" && i === 0), status: "untested",
  }));
  let index = 0;
  try {
    pilot(env, exec, (line) => {
      const result = JSON.parse(line);
      cases[index++].status = result.decision.verdict;
    });
  } catch (error) {
    if (cases[index]?.selected) cases[index].status = "failed";
    throw error;
  } finally {
    log(JSON.stringify({ version: 1, commit, expectedApk: apk, cases }));
  }
}

if (import.meta.main) {
  try {
    runSelection(process.env);
  } catch (error) {
    console.error(JSON.stringify({ error: error.status == null && !error.code && !(error instanceof SyntaxError)
      ? error.message : "Pilot command failed. Inspect local diagnostics." }));
    process.exitCode = 1;
  }
}
