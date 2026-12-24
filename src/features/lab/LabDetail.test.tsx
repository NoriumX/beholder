import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import type { HttpExchange } from "../../store/types";
import { rowsOf, suiteItems } from "./combos";
import { findExchange, LabDetail } from "./LabDetail";
import { LabList } from "./LabList";
import type { Lab, LabRun } from "./types";

const qa = "environments/shop-qa-mx.toml";
const [seller, manager] = ["profiles/seller-mx.toml", "profiles/manager-mx.toml"];
const test = "shop/checkout/apply-discount.yaml";
const passed: LabRun = { ok: true, passed: 1, failed: 0, errored: 0, skipped: 0, startedAt: 1000, durationMs: 5200, steps: [{ index: 0, kind: "await", target: "visible id=order_placed", status: "pass", shot: "/shots/good.png" }] };
const failed: LabRun = {
  ok: false, passed: 1, failed: 1, errored: 0, skipped: 0, startedAt: 2000, durationMs: 9400, device: "Pixel_9",
  steps: [
    { index: 0, kind: "tap", target: "id=btn_pay", status: "pass", requests: ["POST /v1/payments 500"] },
    { index: 1, kind: "await", target: "visible id=order_placed", status: "fail", reason: 'no element matched selector id="order_placed"', artifacts: { screen: "/shots/bad.png" } },
  ],
};
const columns = [{ environment: qa, profile: seller }, { environment: qa, profile: manager }];
const lab = {
  dir: "/lab", running: null, matrices: [], problems: [],
  suites: [{ file: "suites/checkout.toml", scenarios: [test, "shop/checkout/search.yaml"], environment: qa }],
  environments: [{ file: qa, app: "dev.sample" }],
  profiles: [{ file: seller }, { file: manager }],
  tests: [
    { path: test, last: failed, results: [{ ...columns[0], last: passed }, { ...columns[1], last: failed }] },
    { path: "shop/checkout/search.yaml", last: null },
  ],
} as unknown as Lab;

const html = (element: ReactElement) => renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>{element}</QueryClientProvider>);
const rows = rowsOf(lab, suiteItems(lab, "suites/checkout.toml"), columns);

describe("the results table", () => {
  it("names every mark and puts one column per profile", () => {
    const page = html(<LabList lab={lab} groups={[{ file: "suites/checkout.toml", title: "Checkout", rows, shown: rows }]} columns={columns} open={null} onOpen={vi.fn()} />);
    expect(page).toContain("Passed on Shop QA MX, Seller MX");
    expect(page).toContain("Failed on Shop QA MX, Manager MX");
    expect(page).toContain("“order_placed” never appeared");
    expect(page).toContain("1 of 2");
  });
});

describe("the detail of a test", () => {
  const detail = (column?: (typeof columns)[number]) => html(<LabDetail lab={lab} row={rows[0]} column={column} busy={false} onClose={vi.fn()} onRun={vi.fn()} />);

  it("starts on the failure and explains it", () => {
    const page = detail();
    expect(page).toContain("Should show");
    expect(page).toContain("Last request that failed before that");
    expect(page).toContain("POST /v1/payments");
    expect(page).toMatch(/<option value="1" selected="">Failed: Shop QA MX, Manager MX/);
  });

  it("never shows the picture of an earlier run saved in the same place", () => {
    const client = new QueryClient();
    client.setQueryData(["lab-artifact", "/shots/bad.png", 1000], "data:old");
    client.setQueryData(["lab-artifact", "/shots/bad.png", 2000], "data:new");
    const page = renderToStaticMarkup(<QueryClientProvider client={client}><LabDetail lab={lab} row={rows[0]} busy={false} onClose={vi.fn()} onRun={vi.fn()} /></QueryClientProvider>);
    expect(page).toContain("data:new");
    expect(page).not.toContain("data:old");
  });

  it("opens the column that was clicked", () => {
    const page = detail(columns[0]);
    expect(page).toMatch(/<option value="0" selected="">Passed: Shop QA MX, Seller MX/);
    expect(page).not.toContain("Should show");
  });

  it("only links a request made during that run", () => {
    const at = (id: number, started_at: number, path = "/v1/payments") => ({ id, request: { method: "POST", path, started_at } }) as unknown as HttpExchange;
    const line = "POST /v1/payments 500";
    expect(findExchange([at(1, 1000), at(2, 2500), at(3, 2600, "/v1/pay"), at(4, 99_000)], line, failed)?.id).toBe(2);
    expect(findExchange([at(1, 1000)], line, failed)).toBeUndefined();
    const from = (id: number, device: string) => ({ ...at(id, 2500), device });
    const here = { ...failed, device: "emulator-5554" };
    expect(findExchange([from(1, "Pixel_9"), from(2, "Pixel_8")], line, here, [{ name: "Pixel_9", serial: "emulator-5554" }])?.id).toBe(1);
    expect(findExchange([from(2, "Pixel_8")], line, here)).toBeUndefined();
  });
});
