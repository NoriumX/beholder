import { describe, expect, it } from "vitest";
import {
  optimisticSnapshot,
  addRule,
  counterLabel,
  INVALID_HOST,
  DUPLICATE_HOST,
  removeRule,
  renameRule,
  rowsOf,
  summaryLabel,
  switchAction,
  toggleRule,
  toPayload,
  validateHost,
  type HostRule,
  type HostRulesState,
} from "./rules";

const skip: HostRule = { host: "*.b2clogin.com", action: "skip", enabled: true };
const block: HostRule = { host: "ads.example.com", action: "block", enabled: true };

describe("validateHost", () => {
  it("accepts exact hosts and wildcard hosts, lowercased and trimmed", () => {
    expect(validateHost("  API.Example.com ")).toEqual({ ok: true, host: "api.example.com" });
    expect(validateHost("*.b2clogin.com")).toEqual({ ok: true, host: "*.b2clogin.com" });
    expect(validateHost("localhost")).toEqual({ ok: true, host: "localhost" });
  });

  it("rejects schemes, ports, paths, empty labels and stray wildcards", () => {
    for (const bad of [
      "",
      "   ",
      "https://api.example.com",
      "api.example.com:443",
      "api.example.com/v1",
      "a..b.com",
      ".example.com",
      "example.com.",
      "*",
      "*.",
      "*example.com",
      "api.*.com",
      "**.example.com",
      "bad host.com",
    ]) {
      expect(validateHost(bad), bad).toEqual({ ok: false, error: INVALID_HOST });
    }
  });
});

const state = (rules: HostRule[], always: string[] = []): HostRulesState => ({ rules, always });

describe("rule reducers", () => {
  it("adds an enabled skip rule at the end", () => {
    expect(addRule(state([block], ["www.google.com"]), "API.example.com")).toEqual({
      ok: true,
      state: state([block, { host: "api.example.com", action: "skip", enabled: true }], ["www.google.com"]),
    });
  });

  it("rejects invalid and duplicate hosts case-insensitively, built-in hosts included", () => {
    expect(addRule(state([]), "nope://x")).toEqual({ ok: false, error: INVALID_HOST });
    expect(addRule(state([block]), "ADS.example.com")).toEqual({ ok: false, error: DUPLICATE_HOST });
    expect(addRule(state([], ["www.google.com"]), "WWW.google.com")).toEqual({ ok: false, error: DUPLICATE_HOST });
    expect(INVALID_HOST).toBe("Enter a host like api.example.com or *.example.com");
    expect(DUPLICATE_HOST).toBe("That host already has a rule");
  });

  it("toggles, switches action and removes by host without mutating", () => {
    const start = state([skip, block]);
    expect(toggleRule(start, "ads.example.com").rules[1].enabled).toBe(false);
    expect(switchAction(start, "*.b2clogin.com").rules[0].action).toBe("block");
    expect(switchAction(start, "ads.example.com").rules[1].action).toBe("skip");
    expect(removeRule(start, "*.b2clogin.com")).toEqual(state([block]));
    expect(start).toEqual(state([skip, block]));
  });

  it("turns a built-in host into a rule when it is toggled or switched", () => {
    const start = state([skip], ["www.google.com", "play.googleapis.com"]);
    expect(toggleRule(start, "www.google.com")).toEqual(
      state([skip, { host: "www.google.com", action: "skip", enabled: false }], ["play.googleapis.com"]),
    );
    expect(switchAction(start, "www.google.com")).toEqual(
      state([skip, { host: "www.google.com", action: "block", enabled: true }], ["play.googleapis.com"]),
    );
    expect(removeRule(start, "www.google.com")).toEqual(state([skip], ["play.googleapis.com"]));
  });

  it("renames a rule in place and keeps its action and state", () => {
    const start = state([skip, { ...block, enabled: false }]);
    expect(renameRule(start, "ads.example.com", " Ads2.Example.com ")).toEqual({
      ok: true,
      state: state([skip, { host: "ads2.example.com", action: "block", enabled: false }]),
    });
    expect(renameRule(start, "ads.example.com", "ADS.example.com")).toEqual({ ok: true, state: start });
  });

  it("renames a built-in host into an enabled skip rule", () => {
    expect(renameRule(state([], ["www.google.com"]), "www.google.com", "*.google.com")).toEqual({
      ok: true,
      state: state([{ host: "*.google.com", action: "skip", enabled: true }]),
    });
  });

  it("rejects a rename to an invalid or taken host", () => {
    const start = state([skip, block], ["www.google.com"]);
    expect(renameRule(start, "ads.example.com", "bad host")).toEqual({ ok: false, error: INVALID_HOST });
    expect(renameRule(start, "ads.example.com", "*.b2clogin.com")).toEqual({ ok: false, error: DUPLICATE_HOST });
    expect(renameRule(start, "ads.example.com", "www.google.com")).toEqual({ ok: false, error: DUPLICATE_HOST });
  });
});

describe("rows and labels", () => {
  it("lists rules first and built-in hosts after them as enabled skip rows", () => {
    expect(
      rowsOf({ rules: [{ ...block, hits: 9 }], always: ["www.google.com", "ads.example.com"] }),
    ).toEqual([
      { ...block, hits: 9, builtin: false },
      { host: "www.google.com", action: "skip", enabled: true, hits: 0, builtin: true },
    ]);
  });

  it("describes the counter by state", () => {
    const row = (rule: HostRule, hits: number, builtin = false) => ({ ...rule, hits, builtin });
    expect(counterLabel(row(skip, 14))).toBe("14 skipped");
    expect(counterLabel(row(block, 9))).toBe("9 blocked");
    expect(counterLabel(row(block, 0))).toBe("Waiting");
    expect(counterLabel(row({ ...block, enabled: false }, 9))).toBe("Captured");
    expect(counterLabel(row(skip, 0, true))).toBe("Skipped");
  });

  it("summarizes how many rules are on", () => {
    expect(summaryLabel([skip, { ...block, enabled: false }])).toBe("1 of 2 on. Everything else is captured");
    expect(summaryLabel([])).toBe("0 of 0 on. Everything else is captured");
  });

  it("sends rules and built-in hosts without counters", () => {
    expect(toPayload(state([{ ...skip, hits: 3 } as HostRule], ["www.google.com"]))).toEqual({
      rules: [skip],
      always: ["www.google.com"],
    });
  });
});

describe("optimisticSnapshot", () => {
  it("applies the next state at once and keeps known hit counts", () => {
    const prev = {
      rules: [{ host: "a.example.com", action: "skip" as const, enabled: true, hits: 7 }],
      failing: ["b.example.com"],
      always: ["www.google.com"],
    };
    const next = optimisticSnapshot(
      prev,
      state(
        [
          { host: "a.example.com", action: "block", enabled: true },
          { host: "b.example.com", action: "skip", enabled: true },
        ],
        [],
      ),
    );
    expect(next.rules).toEqual([
      { host: "a.example.com", action: "block", enabled: true, hits: 7 },
      { host: "b.example.com", action: "skip", enabled: true, hits: 0 },
    ]);
    expect(next.failing).toEqual([]);
    expect(next.always).toEqual([]);
  });
});
