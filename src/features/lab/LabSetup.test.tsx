import { describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

vi.stubGlobal("window", {});
vi.stubGlobal("localStorage", {
  getItem: () => null,
  setItem: () => {},
  removeItem: () => {},
});

vi.mock("../../lib/tauri", () => ({
  invoke: vi.fn(async () => null),
  pickFolder: vi.fn(async () => null),
  pickApk: vi.fn(async () => null),
}));

const { LabSetup } = await import("./LabSetup");
const { useLabSetup } = await import("./setupStore");

function render(open: boolean) {
  useLabSetup.setState({ open });
  Object.assign(useLabSetup.getInitialState(), { open });
  return renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <LabSetup />
    </QueryClientProvider>,
  );
}

describe("LabSetup", () => {
  it("renders nothing when closed", () => {
    expect(render(false)).toBe("");
  });

  it("lists the setup steps when open", () => {
    const html = render(true);
    for (const title of ["Device", "Argent", "Lab folder", "Environment", "Services", "Test account", "Sign-in test"]) {
      expect(html).toContain(title);
    }
    expect(html).toContain('aria-label="Close setup"');
    expect(html).toContain("Start one in Emulators or connect a phone");
    expect(html).not.toContain("top bar");
  });
});
