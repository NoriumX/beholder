import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { evidenceGroups, parseCrawl } from "./crawl";
import { CrawlMap } from "./CrawlMap";

const main = {
  id: "one", title: "Cart", activity: "test.Main", size: [100, 200], captures: { phone: "screens/cart.png" },
  actions: [{ label: "Item", cmd: "tap 10 10", box: [0, 0, 50, 20] }, { label: "Other", box: [0, 0, 999, 80] }],
};
const action = { from: "one", to: "one", action: "Item", cmd: "tap 10 10" };
const finding = { screen: "one", perturbation: "fontscale", after: "sweep/text.png", rule: "text-cut-off" };
const sample = {
  apk: "cart.apk", screens: [main], edges: [action, action], sweep: { checked: 7 }, seconds: { total: 1.4 },
  findings: [{ ...finding, detail: "Cart" }, { ...finding, detail: "Item" }, { ...finding, perturbation: "dark", after: "sweep/dark.png" }],
};
const from = (patch = {}) => parseCrawl({ document: { ...sample, ...patch }, images: {} });

describe("apksim import", () => {
  it("opens interrupted screen-only crawls without implying that navigation was tested", () => {
    const partial = from({ cut_by: "timeout", edges: undefined, sweep: {}, findings: [] });
    expect(partial.map.screens).toHaveLength(1);
    expect(partial.map.transitions).toEqual([]);
    const html = renderToStaticMarkup(<CrawlMap crawl={partial} />);
    expect(html).toContain("Partial evidence");
    expect(html).toContain("Navigation evidence unavailable");
    expect(html).toContain("0 of 1 images");
    expect(html).not.toContain("passed");
    expect(from({ unexplored: 2 }).warnings).toContain("Exploration did not finish. Some screens may be missing.");
    expect(() => from({ edges: undefined })).toThrow(/edges/);
  });

  it("counts distinct image references across a loop and marks missing files", () => {
    const crawl = parseCrawl({ document: { ...sample, screens: [main, { ...main, id: "two" }],
      edges: [{ ...action, to: "two" }, { ...action, from: "two" }] }, images: {
        "screens/cart.png": "data:image/png;base64,AAAA", "extra.png": "data:image/png;base64,AAAA",
      } });
    const html = renderToStaticMarkup(<CrawlMap crawl={crawl} />);
    expect(html).toContain("1 of 3 images");
    expect(html).toContain("Partial evidence");
    expect(html).toContain("2 screens");
  });

  it("keeps self transitions and tap bounds without adding screens or recording sessions", () => {
    const { map, details, seconds, checks } = from();
    expect(map.screens).toHaveLength(1);
    expect(map.sessions).toEqual([]);
    expect(map.screens[0].elements[0]).toMatchObject({ taps: 2, bounds: [0, 0, 0.5, 0.1] });
    expect(map.screens[0].elements[1].bounds).toBeNull();
    expect(map.transitions).toEqual([{ from: "one", to: "one", count: 2, via: [{ element: "Item", count: 2 }], declared: false }]);
    expect(details.get("one")?.actions).toHaveLength(2);
    expect(evidenceGroups(details.get("one")!).map((g) => g.length)).toEqual([2, 1]);
    expect([seconds, checks]).toEqual([1.4, 7]);
  });

  it("keeps distinct screens with matching titles and reports unresolved destinations and incomplete walks", () => {
    const crawl = from({
      screens: [main, { ...main, id: "two", path: { steps: ["tap 10 10"] } }],
      edges: [{ ...action, to: "two" }, { ...action, from: "two" }, { ...action, to: "gone" }],
      cut_by: ["max-depth"], findings: [{ screen: "*", detail: "Skipped rotation" }],
    });
    expect(crawl.map.transitions.map((t) => [t.from, t.to])).toEqual([["one", "two"], ["two", "one"]]);
    expect(crawl.details.get("two")?.steps).toEqual(["tap 10 10"]);
    expect(crawl.warnings).toHaveLength(3);
    const html = renderToStaticMarkup(<CrawlMap crawl={crawl} onBack={() => {}} />);
    expect(html).toContain("Skipped rotation");
    expect(html).toContain("2 screens");
    expect(html).toContain("Unresolved transitions");
  });

  it("uses only supplied PNGs and keeps evidence visible without image files", () => {
    const crawl = parseCrawl({ document: sample, images: { "screens/cart.png": "https://invalid.example/img", "sweep/text.png": "data:image/png;base64,AAAA" } });
    const html = renderToStaticMarkup(<CrawlMap crawl={crawl} onBack={() => {}} />);
    expect(html).not.toContain("invalid.example");
    expect(html).toContain("data:image/png;base64,AAAA");
    expect(html).toContain("Capture unavailable");
    expect(html).toContain("3 findings");
    expect(html.match(/data-node=/g)).toHaveLength(3);
    expect(html).toContain("2 actions");
    expect(html).toContain("Read-only");
    expect(html).not.toContain("Start mapping");
  });

  it("separates planned conditions, skipped checks and incomplete evidence from passing checks", () => {
    const sweep = { plan: ["rotate", "offline"], checked: 1, skipped: ["offline"] };
    const html = renderToStaticMarkup(<CrawlMap crawl={from({ sweep })} />);
    expect(html).toContain("Planned conditions");
    expect(html).toContain("Skipped check: offline");
    expect(html).not.toContain("passed");
    const partial = from({ sweep: { ...sweep, skipped: undefined }, incomplete: true });
    expect(partial.warnings).toContain("Some planned conditions have no recorded result.");
    expect(partial.warnings).toContain("Exploration did not finish. Some screens may be missing.");
    expect(partial.warnings.join(" ")).not.toContain("offline");
    expect(from({ sweep: { plan: ["rotate"] } }).checks).toBeNull();
  });

  it("rejects missing, duplicate or excessive identities and invalid edges", () => {
    for (const screens of [null, [], [{}], [main, main], Array(1001).fill(main)]) expect(() => from({ screens })).toThrow();
    expect(() => from({ edges: "unknown" })).toThrow();
  });
});
