import { describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { DEFAULT_CONFIG } from "../../lib/theme/config-types";
import { useTraffic } from "../../store/traffic";
import { CreateEmulators } from "./CreateEmulators";

vi.mock("../../lib/tauri", () => ({ invoke: vi.fn(), isTauri: false }));

function form(lab: boolean) {
  const client = new QueryClient();
  client.setQueryData(["avds"], [{ name: "Lab_1" }, { name: "Beholder_Dev" }]);
  client.setQueryData(["profiles"], ["pixel_7"]);
  client.setQueryData(["images", true], [{ api: 36, pkg: "api36", installed: true, abi: "x86_64", tag: "default" }]);
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <CreateEmulators lab={lab} onReady={vi.fn()} />
    </QueryClientProvider>,
  );
}

describe("emulator creation", () => {
  it("shows the GPU preference, installed architecture and free names before a Lab batch starts", () => {
    const state = useTraffic.getInitialState();
    const before = state.uiConfig;
    try {
      state.uiConfig = { ...DEFAULT_CONFIG, emulator: { gpu: "host" } };
      const html = form(true);
      for (const text of ["Host GPU", "Lab_2", "Lab_3", "x86_64", "Create &amp; launch 2 emulators"]) {
        expect(html).toContain(text);
      }
      expect(html).not.toContain("Lab_1");
    } finally {
      state.uiConfig = before;
    }
  });

  it("suggests an unused single-device name and explains capture setup", () => {
    const html = form(false);
    expect(html).toContain("Beholder_Dev_1");
    expect(html).toContain("Emulator default");
    expect(html).toContain("starts capture");
  });
});
