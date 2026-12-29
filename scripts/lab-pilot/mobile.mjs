import { execFileSync } from "node:child_process";
import { setTimeout as wait } from "node:timers/promises";

const elementKey = "element-6066-11e4-a52e-4f735466cecf";
const identifier = (text) => typeof text === "string" && text.trim().length > 0;
const validId = (text) => identifier(text) && /^[a-zA-Z0-9_-]+$/.test(text);
const facts = (values) => Object.entries(values ?? {}).every(([key, value]) =>
  (key.startsWith("text.") && identifier(key.slice(5)) && typeof value === "string") ||
  (key.startsWith("visible.") && identifier(key.slice(8)) && typeof value === "boolean"));

export async function mobile({ endpoint, capabilities, plan, timeoutMs = plan.deadlineMs ?? 25000, authorization }, request = fetch) {
  const url = new URL(endpoint);
  const local = ["localhost", "127.0.0.1", "[::1]"].includes(url.hostname);
  if ((url.protocol !== "https:" && !(local && url.protocol === "http:")) || url.username || url.password || url.search || url.hash) {
    throw new Error("Use HTTPS or a loopback WebDriver endpoint without embedded credentials.");
  }
  const platform = capabilities?.platformName;
  if (!["iOS","Android"].includes(platform) || !Number.isSafeInteger(timeoutMs) || timeoutMs < 1 || timeoutMs > 300000 ||
    (plan.mode && plan.mode !== "regression") || !Object.keys(plan.before ?? {}).length || !facts(plan.before) || !facts(plan.expect) || !Object.keys(plan.expect ?? {}).length ||
    !plan.steps?.length || plan.steps.some((s) => s.order || Object.keys(s.reject ?? {}).length || Object.keys(s.when ?? {}).length ||
      !facts(s.before) || !facts(s.expect) || Object.keys(s.action).length !== 1 ||
      !(identifier(s.action.tap) || (identifier(s.action.type?.into) && typeof s.action.type.text === "string")))) {
    throw new Error("Choose a portable regression with tap, type, text and visibility checks.");
  }
  const root = url.href.replace(/\/$/, "");
  const headers = { "Content-Type": "application/json" };
  if (authorization) headers.Authorization = authorization;
  async function command(method, path, data, ms = 60000) {
    const response = await request(root + path, { method, headers, body: JSON.stringify(data), redirect: "error",
      signal: AbortSignal.timeout(ms) });
    if (!response.ok) throw new Error("WebDriver failed.");
    if (method === "DELETE") return;
    const { value } = await response.json();
    if (value?.error) throw new Error("WebDriver rejected the command.");
    return value;
  }
  const { sessionId } = await command("POST", "/session", { capabilities: { alwaysMatch: capabilities } });
  if (!validId(sessionId)) throw new Error("Missing WebDriver session.");
  const prefix = "/session/" + sessionId;
  let deadline = performance.now() + timeoutMs;
  const send = async (method, path, body) => {
    const remaining = Math.ceil(deadline - performance.now());
    if (remaining <= 0) throw new Error("Step deadline exceeded.");
    const result = await command(method, prefix + path, body, remaining);
    if (performance.now() > deadline) throw new Error("Step deadline exceeded.");
    return result;
  };
  const locate = async (value) => {
    const elements = await send("POST", "/elements", { using: "accessibility id", value });
    if (!Array.isArray(elements) || elements.length > 1 || (elements.length && !validId(elements[0]?.[elementKey]))) {
      throw new Error("Expected a unique accessibility ID.");
    }
    return elements.length ? "/element/" + elements[0][elementKey] : null;
  };
  const check = async (values, once = false) => {
    if (!Object.keys(values ?? {}).length) return "pass";
    let outcome;
    do {
      outcome = "pass";
      for (const [field, expected] of Object.entries(values)) {
        const target = await locate(field.slice(field.indexOf(".") + 1));
        const visible = field.startsWith("visible.");
        if (!target && !visible) { outcome = "inconclusive"; continue; }
        const actual = target ? await send("GET", target + (visible ? "/displayed" : "/text")) : false;
        if (typeof actual !== typeof expected) throw new Error("Missing observation.");
        if (actual !== expected) { outcome = "fail"; break; }
      }
      if (once || outcome === "pass" || deadline - performance.now() <= 100) return outcome;
      await wait(100);
    } while (performance.now() < deadline);
    return outcome;
  };
  let inputs = 0;
  let verdict = "inconclusive";
  try {
    const start = await check(plan.before);
    const goal = start === "pass" ? await check(plan.expect, true) : null;
    if (start !== "pass") verdict = start;
    else if (goal === "pass") verdict = "fail";
    else if (goal === "fail") {
      for (const step of plan.steps) {
        deadline = performance.now() + timeoutMs;
        const ready = await check(step.before);
        if (ready !== "pass") { verdict = ready; break; }
        const { tap, type } = step.action;
        const target = await locate(tap ?? type.into);
        if (!target || performance.now() >= deadline) break;
        if (type) {
          await send("POST", target + "/clear", {});
          if (performance.now() >= deadline) break;
          await send("POST", target + "/value", { text: type.text });
        } else {
          await send("POST", target + "/click", {});
        }
        inputs++;
        verdict = await check(step.expect);
        if (verdict !== "pass") break;
        verdict = inputs === plan.steps.length ? await check(plan.expect) : "inconclusive";
      }
    }
  } catch {
    verdict = "inconclusive";
  } finally {
    await command("DELETE", prefix);
  }
  return { platform, scope: "UI", verdict, inputs };
}

if (import.meta.main) {
  try {
    const plan = JSON.parse(execFileSync(process.env.BEHOLDER_ENGINE ?? "bh-engine", ["plan", process.argv[2]],
      { encoding: "utf8", maxBuffer: 4 * 1024 * 1024, stdio: ["ignore", "pipe", "ignore"] }));
    const result = await mobile({ plan, endpoint: process.env.BEHOLDER_WEBDRIVER_URL,
      capabilities: JSON.parse(process.env.BEHOLDER_CAPABILITIES), authorization: process.env.BEHOLDER_WEBDRIVER_AUTH });
    console.log(JSON.stringify(result));
    process.exitCode = { pass: 0, fail: 1, inconclusive: 2 }[result.verdict];
  } catch {
    console.error("Check the recorded plan, driver configuration and session cleanup.");
    process.exitCode = 3;
  }
}
