import { describe, expect, it } from "vitest";
import { attach, health, labMessages, outcome, reconnect, scenario, screenSources, settle, step, stopTarget, tapFrame, textMismatch, updateTile, updateVideo } from "./canvas";
import { demoDevices, demoFrame } from "./demo";

const alpha = attach(demoDevices[0], 100);
const beta = attach(demoDevices[1], 100);
const snapshot = { ...demoFrame(alpha), capturedAt: 120 };
const connected = updateTile(alpha, alpha, snapshot);

describe("local Canvas", () => {
  it("targets the observed run and connection only while still attached", () => {
    const run = { ...snapshot.run!, done: false, runId: 12 };
    const tile = { ...connected, frame: { ...snapshot, run } };
    expect(stopTarget(tile)).toEqual({ serial: alpha.serial, transport: alpha.transport, runId: 12, startedAt: 101 });
    for (const change of [{ done: true }, { stopped: true }, { runId: undefined }, { startedAt: 100 }, { device: beta.serial }]) {
      expect(stopTarget({ ...tile, frame: { ...snapshot, run: { ...run, ...change } } })).toBeNull();
    }
    expect(stopTarget({ ...tile, offline: true })).toBeNull();
    expect(stopTarget({ ...tile, error: "Lost" })).toBeNull();
  });

  it("follows an emulator that restarts and gives a full canvas to the devices that matter", () => {
    const emulator = (n: number, transport = `${n}`) => ({ serial: `emulator-${n}`, transport, model: "Pixel" });
    const devices = [1, 2, 3, 4, 5].map((n) => emulator(n));
    const full = devices.slice(0, 4).map((d) => attach(d, 100));
    expect(settle(full, devices, [{ serial: "emulator-1" }], 200)).toBe(full);
    expect(settle(full, devices, [{ serial: "emulator-5", since: 150 }], 200)).toEqual([...full.slice(1), attach(devices[4], 150)]);
    const closed = full.map((t, i) => (i === 2 ? { ...t, offline: true } : t));
    expect(settle(closed, devices.filter((d) => d.serial !== "emulator-3"), [{ serial: "emulator-5" }], 200).map((t) => t.serial))
      .toEqual(["emulator-1", "emulator-2", "emulator-4", "emulator-5"]);
    expect(settle(full, devices, devices.map((d) => ({ serial: d.serial })), 200)).toBe(full);
    const gone = [{ ...full[0], offline: true }];
    expect(settle(gone, devices, [], 200)).toBe(gone);
    expect(settle(gone, [emulator(1, "9")], [], 200)).toEqual([attach(emulator(1, "9"), 200)]);
  });

  it("only offers a tap on a recent, idle frame belonging to this attachment", () => {
    expect(tapFrame(connected, 121)).toBe(120);
    expect(tapFrame(connected, 3120)).toBeNull();
    expect(tapFrame({ ...connected, since: 130 }, 140)).toBeNull();
    expect(tapFrame({ ...connected, offline: true }, 140)).toBeNull();
    expect(tapFrame({ ...connected, error: "timeout" }, 140)).toBeNull();
    expect(tapFrame({ ...connected, frame: { ...snapshot, run: { ...snapshot.run!, done: false } } }, 140)).toBeNull();
    expect(tapFrame(updateVideo(connected, alpha, { at: 5100, drawn: 1, dropped: 0, fps: 0 }), 5200)).toBe(5100);
  });

  it("keeps two decoders at most and pauses hidden screens without starving the selection", () => {
    const gamma = { ...alpha, serial: "emulator-5586" };
    const delta = { ...alpha, serial: "emulator-5588" };
    const tiles = [alpha, beta, gamma, delta];
    expect(screenSources(tiles, delta, "video", false, new Set())).toEqual(["video", "snapshots", "snapshots", "video"]);
    expect(screenSources(tiles, alpha, "video", false, new Set([alpha.serial]))).toEqual(["paused", "video", "video", "snapshots"]);
    expect(screenSources(tiles, gamma, "snapshots", true, new Set())).toEqual(["paused", "paused", "snapshots", "paused"]);
    expect(screenSources([{ ...alpha, offline: true }, { ...beta, videoError: "Lost" }, gamma, delta], delta, "video", false, new Set()))
      .toEqual(["paused", "snapshots", "video", "video"]);
  });

  it("extracts expected and actual values only from an exact text mismatch", () => {
    const reason = 'element matched id="price" but its text was "Price 50" (wanted to equal "Price 100")';
    expect(textMismatch(reason)).toEqual({ expected: "Price 100", actual: "Price 50" });
    expect(textMismatch(reason.replace("equal", "contain"))).toBeNull();
    expect(textMismatch("Element not found")).toBeNull();
    expect(textMismatch(null)).toBeNull();
  });

  it("only reconnects the offline serial with a fresh observation boundary", () => {
    const device = { ...demoDevices[0], transport: "9" };
    const offline = updateTile(connected, alpha, null);
    expect(reconnect(connected, device, 400)).toBe(connected);
    expect(reconnect(offline, demoDevices[1], 400)).toBe(offline);
    expect(reconnect(offline, device, 400)).toEqual(attach(device, 400));
  });

  it("refreshes evidence without replacing the snapshot or mislabeling stalled video", () => {
    const live = updateVideo(connected, alpha, { at: 6000, fps: 10, drawn: 10, dropped: 0 });
    const evidence = updateTile(live, alpha, { run: null, requests: [] });
    expect(evidence.frame?.src).toBe(snapshot.src);
    expect(evidence.frame?.capturedAt).toBe(120);
    expect(evidence.frame?.requests).toEqual([]);
    expect(health(evidence, 6100)).toBe("Live");
    expect(health(evidence, 9100)).toBe("Waiting");
    const fallback = updateVideo(evidence, alpha, "Video unavailable");
    expect(health(fallback, 11200)).toBe("Stale");
    expect(health(updateTile(fallback, alpha, { ...snapshot, capturedAt: 11200 }), 11201)).toBe("Connected");
  });

  it("drops late video when a device goes offline or the serial is reused", () => {
    const online = updateVideo(connected, alpha, { at: 140, fps: 10, drawn: 10, dropped: 0 });
    const offline = updateTile(online, alpha, null);
    expect(offline.video).toBeUndefined();
    for (const tile of [offline, beta, attach(alpha, 200)]) {
      expect(updateVideo(tile, alpha, { at: 500, fps: 30, drawn: 30, dropped: 0 })).toBe(tile);
      expect(updateVideo(tile, alpha, "Decoder failed")).toBe(tile);
    }
  });

  it("keeps the last screen, marks it stale and recovers when the transport is healthy", () => {
    expect(health(alpha, 101)).toBe("Connecting");
    expect(health(connected, 121)).toBe("Connected");
    expect(health(connected, 5120)).toBe("Stale");
    const failed = updateTile(connected, alpha, "adb timed out");
    expect(health(failed, 122)).toBe("Stale");
    expect(failed.frame).toEqual(snapshot);
    const next = updateTile(failed, alpha, { ...snapshot, capturedAt: 130, build: null });
    expect(next.frame?.build).toBe(snapshot.build);
    expect(health(next, 130)).toBe("Connected");
  });

  it("freezes an offline tile and rejects late results after transport or session changes", () => {
    const offline = updateTile(connected, alpha, null);
    expect(health(offline, 130)).toBe("Offline");
    expect(offline.frame).toBe(connected.frame);
    expect(updateTile(offline, alpha, snapshot)).toBe(offline);
    for (const next of [beta, attach(alpha, 200), attach({ ...alpha, transport: "9" }, 100)]) {
      expect(updateTile(next, alpha, snapshot)).toBe(next);
      expect(updateTile(next, alpha, null)).toBe(next);
      expect(next.frame).toBeUndefined();
    }
  });

  it("keeps separate observations even when both responses succeeded", () => {
    const other = demoFrame(beta);
    expect(snapshot.requests[0].status).toBe(200);
    expect(other.requests[0].status).toBe(200);
    expect(other.requests[0].path).not.toBe(snapshot.requests[0].path);
    expect(outcome(snapshot.run)).toBe("Passed");
    expect(outcome(other.run)).toBe("Failed");
    expect(scenario(other.run)).toBe("Price lookup");
    expect(step(other.run)).toBe("Step 2 · Price 100");
  });

  it("does not invent a passing result for missing, running, cancelled or skipped cases", () => {
    const run = snapshot.run!;
    expect(outcome(null)).toBe("Idle");
    expect(outcome({ ...run, done: false })).toBe("Running");
    expect(outcome({ ...run, stopped: true })).toBe("Stopped");
    expect(outcome({ ...run, results: [] })).toBe("No verdict");
    expect(outcome({ ...run, results: run.results?.map((row) => ({ ...row, skipped: true })) })).toBe("No verdict");
    expect(outcome({ ...run, error: "Preparation failed" })).toBe("Failed");
  });

  it("shows the failing assertion even when Lab reports no runner error", () => {
    const stepFailure = { step: 2, reason: "Expected 100" };
    expect(labMessages({ ...snapshot.run!, stepFailure, error: undefined })).toEqual(["Step 2 · Expected 100"]);
    expect(labMessages(null)).toEqual([]);
  });
});
