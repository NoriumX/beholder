import { beforeEach, describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { Answer, DataFolder, DataInUse } from "./types";

vi.stubGlobal("window", {});
vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {}, removeItem: () => {} });

const { DataView } = await import("./DataView");
const { useDataView } = await import("./store");
const { asKind } = await import("./answers");
const { useTraffic } = await import("../../store/traffic");
const { dataFolderKey, dataInUseKey } = await import("../../queries/data");

const orders: Answer = {
  id: "orders", method: "GET", path: "/v1/orders", query: {}, host: null, body_contains: null, status: 200, json: '[{"id":7}]', lost: false, then: [], enabled: true,
};
const folder: DataFolder = {
  dir: "/lab", exists: true, hosts: ["qa.example.test"], base: [orders, { ...orders, id: "credit", path: "/v1/credit", json: '{"debt":0}' }],
  states: [{ name: "recover", title: "Orders recover", about: "", group: "Orders", changes: [asKind("recover", orders, orders)] }],
  problems: [],
};

function render(data: DataFolder, inUse: DataInUse | null = null) {
  const client = new QueryClient();
  client.setQueryData(dataFolderKey, data);
  client.setQueryData(dataInUseKey("emulator-5554", true), inUse);
  return renderToStaticMarkup(<QueryClientProvider client={client}><DataView /></QueryClientProvider>);
}

const open = (patch: Partial<ReturnType<typeof useDataView.getState>>) => Object.assign(useDataView.getInitialState(), patch);

beforeEach(() => {
  open({ state: null, answer: null, drafts: {} });
  Object.assign(useTraffic.getInitialState(), { targetSerial: "emulator-5554", captureOn: true });
});

describe("DataView", () => {
  it("guides the first steps", () => {
    expect(render({ ...folder, dir: null })).toContain("Choose a Lab folder");
    const start = render({ ...folder, exists: false });
    expect(start).toContain("Create the base");
    expect(start).not.toContain("New state");
  });

  it("shows what the app receives in a state and offers the quick cases", () => {
    open({ state: "recover" });
    const html = render(folder);
    expect(html).toContain("500, then 1 item");
    expect(html).toMatch(/aria-pressed="true"[^>]*>Fails, then recovers/);
    expect(html).toContain("From request 2");
    expect(html).toContain("data/states/recover.toml");
    expect(html).toContain("The app uses its real servers");
  });

  it("does not offer the quick cases in the base", () => {
    const html = render(folder);
    expect(html).not.toContain("What should happen?");
    expect(html).toContain("data/base.toml");
  });

  it("cannot be used on a phone without a capture", () => {
    Object.assign(useTraffic.getInitialState(), { captureOn: false });
    const html = render(folder);
    expect(html).toMatch(/disabled=""[^>]*>(?:(?!<\/button>).)*Use on this phone/);
    expect(html).toContain("Start a capture to use it");
  });

  it("reports what the app asked for and has no answer", () => {
    const inUse: DataInUse = {
      serial: "emulator-5554", stale: true, name: "base", unused: ["credit"],
      unknown: [{ method: "GET", host: "qa.example.test", path: "/v1/price" }, { method: "CONNECT", host: "pay.example.test", path: "" }],
    };
    const html = render(folder, inUse);
    expect(html).toContain("2 requests without an answer");
    expect(html).toContain("GET /v1/price");
    expect(html).toContain("Beholder cannot read this server");
    expect(html.match(/Not requested yet/g)).toHaveLength(1);
    expect(html).toContain("The files changed after this phone started using them.");
    expect(html).toContain("In use on emulator-5554");
    open({ state: "recover" });
    expect(render(folder, inUse)).toContain("Another state is in use");
  });

  it("names the file that has a problem", () => {
    const html = render({ ...folder, base: [], states: [], problems: [{ file: "data/base.toml", error: "orders: json: EOF" }] });
    expect(html).toContain("data/base.toml: orders: json: EOF");
    expect(html).not.toContain("No answers yet");
  });

  it("keeps an edit until it is saved and blocks a broken one", () => {
    open({ state: "recover", answer: "credit", drafts: { "recover/credit": { ...folder.base[1], json: "{" } } });
    const html = render(folder);
    expect(html).toContain("Not saved");
    expect(html).toContain("The JSON is not valid");
    expect(html).toMatch(/type="submit"[^>]*disabled=""/);
    open({ drafts: {} });
    expect(render(folder)).not.toContain("Not saved");
  });
});
