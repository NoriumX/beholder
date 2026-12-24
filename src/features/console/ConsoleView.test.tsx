import { beforeEach, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

vi.mock("../../lib/tauri", () => ({ isTauri: true, invoke: vi.fn(async () => undefined) }));
vi.stubGlobal("window", {});
vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {}, removeItem: () => {} });

const { ConsoleView } = await import("./ConsoleView");
const { useConsole } = await import("../../store/console");
const { useTraffic } = await import("../../store/traffic");

function render(streaming: string | null, running = true) {
  Object.assign(useConsole.getInitialState(), { serial: streaming, running });
  const client = new QueryClient();
  client.setQueryData(["adb-devices"], [
    { serial: "emulator-5554", state: "Online", is_emulator: true, model: null },
    { serial: "R5CT91", state: "Online", is_emulator: false, model: "SM S911B" },
  ]);
  client.setQueryData(["avds"], [{ name: "Pixel_9", serial: "emulator-5554", running: true }]);
  return renderToStaticMarkup(<QueryClientProvider client={client}><ConsoleView /></QueryClientProvider>);
}

beforeEach(() => {
  Object.assign(useTraffic.getInitialState(), { targetSerial: "R5CT91", targetAvd: null, targetName: "SM S911B", targetKind: "device" });
});

it("never shows the logs of one device under the tab of another", () => {
  const html = render("emulator-5554");
  expect(html).toContain("Reading the logs of Pixel 9");
  expect(html).toContain("Start on SM S911B");
  expect(html).toContain("Back to Pixel 9");
  expect(html).not.toContain('aria-label="Console pane"');
});

it("shows the console of the device being read, and an idle one for a device that never started", () => {
  expect(render("R5CT91")).toContain('aria-label="Console pane"');
  expect(render("emulator-5554", false)).toContain('aria-label="Start"');
});
