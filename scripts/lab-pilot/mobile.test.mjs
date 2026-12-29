import { expect, it, vi } from "vitest";
import { mobile } from "./mobile.mjs";

const plan = { before: { "text.sum": "1" }, steps: [{ action: { tap: "increase" } }], expect: { "text.sum": "2" } };
const caps = { platformName: "iOS", "appium:automationName": "XCUITest" };
it("checks a portable recording on a WebDriver device and closes sessions on failures", async () => {
  for (const value of ["2","3"]) {
    const calls = [];
    let shown = "1";
    const request = vi.fn(async (url, args) => {
      calls.push([String(url), args.method]);
      if (String(url).endsWith("/click")) shown = value;
      return Response.json({ value: String(url).endsWith("/session") ? { sessionId: "session1" } :
        String(url).endsWith("/elements") ? [{ "element-6066-11e4-a52e-4f735466cecf": "item" }] : shown });
    });
    const result = await mobile({ endpoint: "http://127.0.0.1:4723", capabilities: caps, plan, timeoutMs: 80 }, request);
    expect(result.verdict).toBe(value === "2" ? "pass" : "fail");
    expect(calls.filter(([url]) => url.endsWith("/click"))).toHaveLength(1);
    expect(calls.at(-1)).toEqual(["http://127.0.0.1:4723/session/session1", "DELETE"]);
  }
});
it("refuses untrusted endpoints and unsupported checks before starting a session", async () => {
  const request = vi.fn();
  for (const [endpoint, steps] of [["http://example.test",plan.steps], ["https://example.test",[{ action: { tap:"go" },order:{} }]]]) {
    await expect(mobile({ endpoint, capabilities:caps, plan:{...plan,steps} },request)).rejects.toThrow();
  }
  expect(request).not.toHaveBeenCalled();
});

it("never taps an ambiguous element and releases the session", async () => {
  const request = vi.fn(async (url) => Response.json({ value: String(url).endsWith("/session")
    ? { sessionId: "one" } : [{},{}] }));
  const result = await mobile({ endpoint:"https://example.test/wd/hub", capabilities: caps, plan }, request);
  expect(result.verdict).toBe("inconclusive");
  expect(request.mock.calls.some(([url]) => url.endsWith("/click"))).toBe(false);
  expect(request.mock.calls.at(-1)[1].method).toBe("DELETE");
});

it("requires proof that the goal was initially unmet before sending input", async () => {
  for (const [initial, verdict] of [["2","fail"], [null,"inconclusive"]]) {
    const request = vi.fn(async (url, options) => {
      const goal = options.body && JSON.parse(options.body).value === "sum";
      const element = { "element-6066-11e4-a52e-4f735466cecf": "item" };
      const value = url.endsWith("/session") ? { sessionId:"s" } : url.endsWith("/elements") ?
        (goal && !initial ? [] : [element]) : url.endsWith("/displayed") ? true : initial;
      return Response.json({ value });
    });
    const result = await mobile({ endpoint:"http://localhost:4723", capabilities:caps, timeoutMs:80,
      plan:{...plan, before: { "visible.increase":true } } }, request);
    expect(result).toMatchObject({verdict, inputs:0});
    expect(request.mock.calls.at(-1)[1].method).toBe("DELETE");
  }
});
