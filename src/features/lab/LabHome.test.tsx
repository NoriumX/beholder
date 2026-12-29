import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it } from "vitest";
import { labQueryKey } from "../../queries/lab";
import { LabCanvas } from "./LabDevices";
import { LabHome } from "./LabHome";
import { LabView } from "./LabView";
import { useLabSession } from "./setupStore";
import type { Lab } from "./types";

const qa = "environments/shop-qa-mx.toml";
const test = "shop/checkout/apply-discount.yaml";
const lab = {
  dir: "/lab", running: null, matrices: [], problems: [],
  suites: [{ file: "suites/checkout.toml", scenarios: [test, "shop/checkout/search.yaml"], environment: qa }],
  environments: [{ file: qa, app: "dev.sample" }],
  tests: [{ path: test, last: null }, { path: "shop/checkout/search.yaml", last: null }],
} as unknown as Lab;

function page(data: Lab = lab, view = <LabHome />) {
  const client = new QueryClient();
  client.setQueryData(labQueryKey, data);
  return renderToStaticMarkup(<QueryClientProvider client={client}>{view}</QueryClientProvider>);
}

afterEach(() => useLabSession.setState({ library: false, pendingTest: null }));

describe("the Lab screen", () => {
  it("says on the canvas which emulator is starting, instead of asking you to start one", () => {
    const canvas = (queue: Lab["queue"]) => page(lab, <LabCanvas lab={{ ...lab, queue }} rows={[]} columns={[]} open={null} onOpen={() => {}} bar={() => null} />);
    const queue = { startedAt: 1, tests: [test], columns: [{ environment: qa, profile: "", avd: "Shop_Phone", state: "starting" as const, total: 1 }] };
    expect(canvas(queue)).toContain("Starting Shop Phone");
    expect(canvas({ ...queue, done: true })).not.toContain("Starting Shop Phone");
  });

  it("opens the Library on the tests, not on another Lab", () => {
    const html = page(lab, <LabView />);
    expect(html).toContain('aria-label="Search tests"');
    expect(html).toMatch(/aria-current="page"[^>]*>.*?checkout/);
    expect(html).not.toMatch(/Build your first scenario|<h1[^>]*>.*?Lab<\/h1>/);
  });

  it("reads as one sentence with one main action", () => {
    const html = page();
    expect(html).toContain("What do you want to test? Checkout");
    expect(html).toContain("Which app and server? Shop QA MX");
    expect(html).toContain("Who is using the app? Default profile");
    expect(html).toContain("Run 2 tests");
    expect(html).toContain("Not run");
  });

  it("says what is missing instead of offering an impossible run", () => {
    const html = page({ ...lab, environments: [] });
    expect(html).toContain("Choose an environment");
    expect(html).toMatch(/<button[^>]*disabled=""[^>]*>.*?Run 2 tests/);
  });

  it("keeps suite creation with the page actions and avoids a zero-test run", () => {
    const html = page({ ...lab, tests: [], suites: [{ ...lab.suites![0], scenarios: [] }] });
    expect(html.split("</header>")[0]).toContain("New suite");
    expect(html).not.toMatch(/Run 0 tests|Complete the line above/);
    expect(html).toContain("These tests are empty");
    expect(html).toContain("What do you want to test? Checkout");
  });

  it("offers Stop and the progress while the queue runs", () => {
    const queue = { startedAt: 5, done: false, tests: ["suites/checkout.toml"], columns: [{ environment: qa, profile: "", state: "running", total: 2 }] };
    const html = page({ ...lab, queue } as unknown as Lab);
    expect(html).toContain("0 of 2 done");
    expect(html).toContain("View suite progress");
    expect(html).toContain("Stop");
    expect(html).not.toContain("Run 2 tests");
  });

  it("opens the Library for a test chosen elsewhere", () => {
    useLabSession.getState().selectTest(test);
    expect(useLabSession.getState().library).toBe(true);
  });
});
it("opens the release workspace directly and keeps setup, library and core actions reachable", () => {
  const html = page({ ...lab, suites: [], tests: [], catalog: [] });
  expect(html).toContain('aria-label="Lab navigation"');
  for (const label of ["Overview","Requirements","Scenarios","Test suites","Test runs","Coverage","Defects","Reports","Devices &amp; environments","Settings","Library","Create test","Generate scenarios","Run regression","Set up Lab","Create your first test"]) {
    expect(html).toContain(label);
  }
  expect(html).toMatch(/aria-current="page"[^>]*>.*?Overview/);
  expect(html).not.toContain("Release verified");
});
