import { expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { demoReport } from "../metrics/demoReport";
import { reportKey } from "../metrics/report";
import { SessionMap, ScreenMetrics } from "./SessionMap";
import { useTraffic } from "../../store/traffic";

it("opens a selected session screen with its readings even without saved screenshots", () => {
  const html = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>
    <SessionMap report={demoReport} initial="SEARCH" onBack={vi.fn()} />
  </QueryClientProvider>);
  for (const text of ["SEARCH", "4.97 s", "View in Metrics", "Memory per visit", "Requests per visit", "HOME"]) expect(html).toContain(text);
  expect(html).not.toMatch(/NaN|Infinity|undefined ms/);
});

it("never connects saved maps from unrelated apps by screen name alone", () => {
  const client = new QueryClient();
  client.setQueryData(reportKey(null), demoReport);
  const view = (app: string) => renderToStaticMarkup(<QueryClientProvider client={client}><ScreenMetrics app={app} screen="HOME" /></QueryClientProvider>);
  expect(view(demoReport.app!.package)).toContain("View in Metrics");
  expect(view("other")).not.toContain("View in Metrics");
});

it("passes a one-shot screen selection between views and clears it with traffic", () => {
  useTraffic.getState().openScreenMetrics("screenmap", "HOME");
  expect(useTraffic.getState()).toMatchObject({ activeView: "screenmap", metricScreen: "HOME" });
  useTraffic.getState().openScreenMetrics("metrics", "HOME");
  expect(useTraffic.getState().activeView).toBe("metrics");
  useTraffic.getState().clear();
  expect(useTraffic.getState().metricScreen).toBeNull();
});
