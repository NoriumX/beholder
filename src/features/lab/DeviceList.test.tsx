import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { DeviceList } from "./DeviceList";
import type { LabRunning } from "./types";

const suite = { file: "suites/demo.toml", scenarios: ["cart.yaml"] };
const device = { serial: "emulator-5554", name: "Pixel", emulator: true, busy: false };
const run: LabRunning = { serial: device.serial, phase: "Launching", matrix: null, step: 3, queue: [], startedAt: 1, row: "cart", suite: suite.file };

function render(running: LabRunning) {
  return renderToStaticMarkup(<DeviceList lab={{}} suites={[suite, { file: "suites/other.toml", scenarios: ["cart.yaml"] }]} suite={suite.file} choose={vi.fn()} onOpen={vi.fn()} onStop={vi.fn()} pending={false}
    devices={[
      { ...device, busy: !running.done, run: running },
      { ...device, serial: "emulator-5556", name: "Pixel 2", file: suite.file, lane: { ms: 1300, parts: [{ name: "cart", ms: 1300 }] } },
      { serial: "ABC", name: "Phone", emulator: false, busy: false },
    ]} />);
}

describe("device list", () => {
  it("shows assignment and progress in a single list without screen controls or media", () => {
    const html = render(run);
    for (const text of ["Device status", "Launching", "Step 3", "Suite on emulator-5556", "Ready", "Available", "Physical device"]) {
      expect(html).toContain(text);
    }
    expect(html).not.toMatch(/<img|<video|<canvas|Watch|Show screen|Device layout/);
  });

  it("offers a stop action only for the active device", () => {
    expect(render(run)).toContain('aria-label="Stop emulator-5554"');
    expect(render(run)).not.toContain('aria-label="Stop emulator-5556"');
    expect(render({ ...run, done: true })).not.toContain('aria-label="Stop emulator-5554"');
  });

  it("distinguishes stopped, failed, passed and incomplete runs", () => {
    const done = { ...run, done: true };
    expect(render(done)).toContain("Finished");
    expect(render({ ...done, stopped: true })).toContain("Stopped");
    expect(render({ ...done, error: "device offline" })).toContain("Failed");
    expect(render({ ...done, results: [{ scenario: "cart", row: "cart", ok: true, error: null }] })).toContain("Passed");
  });
});
