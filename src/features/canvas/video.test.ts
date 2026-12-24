import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { playVideo } from "./video";

vi.mock("@tauri-apps/api/core", () => ({
  Channel: class { id = 7 },
  invoke: vi.fn().mockResolvedValue(undefined),
}));

const report = vi.fn();
const drawImage = vi.fn();
const close = vi.fn();
let callbacks: VideoDecoderInit;
let paint: FrameRequestCallback;

class Decoder {
  static isConfigSupported = vi.fn().mockResolvedValue({ supported: true });
  constructor(init: VideoDecoderInit) { callbacks = init; }
  configure = vi.fn();
  decode = vi.fn();
  close = close;
}

function start() {
  const canvas = { dataset: {}, getContext: () => ({ drawImage }) } as unknown as HTMLCanvasElement;
  return playVideo(canvas, "emulator-5554", "12", report);
}

beforeEach(() => {
  vi.clearAllMocks();
  vi.useFakeTimers();
  vi.stubGlobal("window", globalThis);
  vi.stubGlobal("requestAnimationFrame", vi.fn((callback) => { paint = callback; return 1; }));
  vi.stubGlobal("cancelAnimationFrame", vi.fn());
  vi.stubGlobal("VideoDecoder", Decoder);
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("live screen", () => {
  it("reports live only after rendering and closes every frame, including late frames", () => {
    const stop = start();
    expect(report).not.toHaveBeenCalled();
    expect(invoke).toHaveBeenCalledWith("canvas_video", expect.objectContaining({ serial: "emulator-5554", transport: "12" }));
    const release = vi.fn();
    const frame = { displayWidth: 720, displayHeight: 1600, close: release } as unknown as VideoFrame;
    callbacks.output(frame);
    paint(0);
    expect(drawImage).toHaveBeenCalledTimes(1);
    expect(report).toHaveBeenCalledWith(expect.objectContaining({ fps: 0 }));
    stop?.();
    callbacks.output(frame);
    expect(release).toHaveBeenCalledTimes(2);
    expect(drawImage).toHaveBeenCalledTimes(1);
    expect(close).toHaveBeenCalledTimes(1);
    expect(invoke).toHaveBeenLastCalledWith("canvas_video_feedback", { id: 7, stop: true });
  });

  it("draws the latest frame per repaint and releases pending frames on detach", () => {
    const stop = start();
    const frame = () => ({ displayWidth: 720, displayHeight: 1600, close: vi.fn() }) as unknown as VideoFrame;
    const first = frame(), second = frame(), third = frame();
    callbacks.output(first);
    callbacks.output(second);
    expect(first.close).toHaveBeenCalledOnce();
    expect(requestAnimationFrame).toHaveBeenCalledOnce();
    expect(drawImage).not.toHaveBeenCalled();
    paint(16);
    expect(drawImage).toHaveBeenCalledWith(second, 0, 0);
    expect(second.close).toHaveBeenCalledOnce();
    expect(report).toHaveBeenCalledWith(expect.objectContaining({ drawn: 1, dropped: 1 }));
    callbacks.output(third);
    stop?.();
    expect(cancelAnimationFrame).toHaveBeenCalledWith(1);
    expect(third.close).toHaveBeenCalledOnce();
    paint(32);
    expect(drawImage).toHaveBeenCalledTimes(1);
  });

  it("keeps live video running when the WebView suspends repaint callbacks", () => {
    const stop = start();
    const release = vi.fn();
    callbacks.output({ displayWidth: 720, displayHeight: 1600, close: release } as unknown as VideoFrame);
    vi.advanceTimersByTime(51);
    expect(drawImage).toHaveBeenCalledOnce();
    expect(release).toHaveBeenCalledOnce();
    paint(100);
    expect(drawImage).toHaveBeenCalledOnce();
    stop?.();
    expect(vi.getTimerCount()).toBe(0);
  });

  it("does not throttle regular frames when both animation and timer callbacks are delayed", () => {
    const stop = start();
    const now = Date.now();
    for (let i = 1; i <= 10; i++) {
      vi.setSystemTime(now + i * 100);
      callbacks.output({ displayWidth: 720, displayHeight: 1600, close: vi.fn() } as unknown as VideoFrame);
    }
    expect(drawImage).toHaveBeenCalledTimes(10);
    expect(requestAnimationFrame).not.toHaveBeenCalled();
    stop?.();
  });

  it("falls back once when playback stalls and releases the stream", () => {
    const stop = start();
    vi.advanceTimersByTime(6000);
    expect(report).toHaveBeenCalledWith("No new video frames for 5 seconds.");
    stop?.();
    expect(report).toHaveBeenCalledTimes(1);
    expect(close).toHaveBeenCalledTimes(1);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("leaves the recorder stopped on a WebView without a decoder", () => {
    vi.stubGlobal("VideoDecoder", undefined);
    start();
    expect(report).toHaveBeenCalledWith("This WebView cannot decode live video.");
    expect(invoke).not.toHaveBeenCalled();
  });
});
