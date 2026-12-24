import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { labQueryKey } from "../../queries/lab";
import { screenshotQueryKey } from "../../queries/screenmap";
import { map, status } from "./fixtures";
import { MapTestDialog } from "./MapTestDialog";
import { addCheck, testPath } from "./testPath";

function render(target: string, folder = true, shot = false, path = testPath(status, target)) {
  const client = new QueryClient();
  client.setQueryData(labQueryKey, folder ? { dir: "lab", tests: [{ path: ".argent/e2e/check-home.yaml" }] } : null);
  if (shot) client.setQueryData(screenshotQueryKey(map.app, target, map.screens[0].lastSeen), "data:image/png;base64,AAAA");
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <MapTestDialog draft={{ map, path }} onClose={() => {}} />
    </QueryClientProvider>,
  );
}

describe("map test builder", () => {
  it("offers a read-only value directly without adding a tap suggestion", () => {
    const path = testPath(status, "DETAIL");
    path[1].screen = { ...path[1].screen, readOnlyIds: ["delivery_status"] };
    const html = render("DETAIL", true, false, path);
    expect(html).toContain('aria-label="Check delivery_status"');
    expect(html).not.toContain("No screenshot or testIDs recorded");
    expect(html.match(/<datalist id="map-test-ids">.*?<\/datalist>/)?.[0]).not.toContain("delivery_status");
    expect(html).toContain('<option value="delivery_status">Read-only</option>');
  });

  it("distinguishes steps that reuse the same button and requires the next label", () => {
    const path = testPath(status, "HOME");
    path[0].check.equals = "View offers";
    const html = render("HOME", true, false, addCheck(path, "recheck"));
    expect(html).toContain("Tap and check new text");
    expect(html).toContain('title="View offers"');
    expect(html).toContain("Enter the expected text");
    expect(html).toContain("Review 1 step before saving");
  });

  it("offers a new filename, screenshot targets and only recorded destinations", () => {
    const html = render("HOME", true, true);
    expect(html).toContain(".argent/e2e/check-home-2.yaml");
    expect(html).toContain('aria-label="Check btn_settings"');
    expect(html).toContain("DETAIL · btn_next");
    expect(html).not.toContain("SETTINGS");
    expect(html).toContain("Create in Lab");
    expect(html).not.toContain("Run test");
  });

  it("offers local checks even on a screen without outgoing transitions", () => {
    const html = render("DETAIL");
    expect(html).toContain("Tap, then check");
    expect(html).toContain("Check another element");
    expect(html).not.toContain("Recorded destinations");
  });

  it("points to a missing check and keeps saving disabled", () => {
    const html = render("DETAIL");
    expect(html).toContain("Review 1 step before saving");
    expect(html).toMatch(/<button[^>]*disabled=""[^>]*>(?:(?!<\/button>).)*Create in Lab/);
  });

  it("lets the user select a folder while keeping the draft", () => {
    const html = render("HOME", false);
    expect(html).toContain("Choose Lab folder");
    expect(html).toContain("btn_next");
    expect(html).not.toContain("Create in Lab");
  });
});
