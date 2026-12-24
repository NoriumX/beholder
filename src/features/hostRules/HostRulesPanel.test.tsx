import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { HostRulesPanelView } from "./HostRulesPanel";
import type { HostRuleStatus } from "./rules";

const rules: HostRuleStatus[] = [
  { host: "*.b2clogin.com", action: "skip", enabled: true, hits: 14 },
  { host: "ads.example.com", action: "block", enabled: true, hits: 9 },
  { host: "old.example.com", action: "skip", enabled: false, hits: 3 },
];

function render(props: Partial<Parameters<typeof HostRulesPanelView>[0]> = {}) {
  return renderToStaticMarkup(
    <HostRulesPanelView rules={rules} failing={[]} always={[]} error={null} onCommit={() => {}} {...props} />,
  );
}

describe("HostRulesPanelView", () => {
  it("renders skip, block and off rows with switches, counters and actions", () => {
    const html = render();
    expect(html).toContain("Host rules");
    expect(html).toContain("2 of 3 on. Everything else is captured");
    expect(html).toContain('placeholder="Add a host, like *.b2clogin.com, and press Enter"');
    expect(html.match(/role="switch"/g)).toHaveLength(3);
    expect(html.match(/role="switch" aria-checked="true"/g)).toHaveLength(2);
    expect(html).toContain("*.b2clogin.com");
    expect(html).toContain("14 skipped");
    expect(html).toContain("9 blocked");
    expect(html).toContain(">Captured<");
    expect(html).toContain(">Skip<");
    expect(html).toContain(">Block<");
    expect(html).toContain('aria-label="Remove ads.example.com"');
    expect(html).toContain('aria-label="Turn off ads.example.com"');
    expect(html).toContain('aria-label="Turn on old.example.com"');
    expect(html).toContain("opacity-50");
    expect(html).not.toContain("No rules yet");
    expect(html).not.toContain("Failing in this capture");
  });

  it("shows Waiting for an enabled rule with no hits", () => {
    expect(render({ rules: [{ ...rules[0], hits: 0 }] })).toContain(">Waiting<");
  });

  it("shows the empty state", () => {
    const html = render({ rules: [] });
    expect(html).toContain("No rules yet. Everything is being captured.");
    expect(html).toContain("0 of 0 on. Everything else is captured");
  });

  it("shows the failing strip with one chip per host and the inline error", () => {
    const html = render({ failing: ["login.example.com", "pay.example.com"], error: "could not write config" });
    expect(html).toContain("Failing in this capture");
    expect(html).toContain("login.example.com");
    expect(html).toContain('aria-label="Skip login.example.com"');
    expect(html).toContain('aria-label="Skip pay.example.com"');
    expect(html).toContain("could not write config");
  });
});

describe("HostRulesPanelView built-in hosts", () => {
  it("shows tls_bypass_hosts entries as editable rows in the same list", () => {
    const html = render({ rules: [rules[0]], always: ["www.google.com", "play.googleapis.com"] });
    expect(html.match(/role="switch" aria-checked="true"/g)).toHaveLength(3);
    expect(html).toContain("3 of 3 on. Everything else is captured");
    expect(html).toContain('aria-label="Turn off www.google.com"');
    expect(html).toContain('aria-label="Remove play.googleapis.com"');
    expect(html).toContain(">Skipped<");
    expect(html).not.toContain("Always skipped");
    expect(html).not.toContain("No rules yet");
  });

  it("makes every host name editable", () => {
    const html = render({ always: ["www.google.com"] });
    expect(html).toContain('aria-label="Rename *.b2clogin.com"');
    expect(html).toContain('aria-label="Rename www.google.com"');
  });
});
