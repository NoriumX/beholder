import { renderToStaticMarkup } from "react-dom/server";
import { expect, it, vi } from "vitest";
import { PreviewMap } from "./PreviewCanvas";

const serials: [string, string] = ["emulator-5600", "emulator-5602"];
const fleet = { serials, pin: "a".repeat(64) };
const [a, b] = serials;

it("draws the planned stages without asserting that a device passed", () => {
  const html = renderToStaticMarkup(<PreviewMap rows={{}} busy={false} stopping={[]} stop={vi.fn()} />);
  expect(html).toContain("Canvas workspace");
  expect(html.match(/data-node=/g)).toHaveLength(8);
  expect(html).toContain("Inspect emulator 1 Sign-in · Pending");
  expect(html).toContain("Inspect emulator 2 Payment preview · Pending");
  expect(html).not.toContain("Preview verified");
});

it("separates both clients and exposes stop only on the active device", () => {
  const rows = { [a]: { serial: a, step: 2 }, [b]: { serial: b, step: 1, status: "stopped" as const } };
  const html = renderToStaticMarkup(<PreviewMap fleet={fleet} rows={rows} busy stopping={[]} stop={vi.fn()} />);
  expect(html).toContain("Inspect emulator 1 Sign-in · Passed");
  expect(html).toContain("Inspect emulator 1 Catalog · Running");
  expect(html).toContain("Inspect emulator 2 Sign-in · Stopped");
  expect(html).toContain("Stop " + a);
  expect(html).not.toContain("Stop " + b);
  expect(html).not.toContain("Preview verified");
});

it("marks a preview as failed if the device finished without verified receipts", () => {
  const rows = { [a]: { serial: a, step: 4, status: "failed" as const }, [b]: { serial: b, step: 4, status: "passed" as const } };
  const html = renderToStaticMarkup(<PreviewMap fleet={fleet} rows={rows} busy={false} stopping={[]} stop={vi.fn()} />);
  expect(html).toContain("Inspect emulator 1 Payment preview · Failed");
  expect(html).toContain("Inspect emulator 2 Payment preview · Passed");
  expect(html.match(/Preview verified/g)).toHaveLength(1);
});
