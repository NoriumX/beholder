import { describe, expect, it } from "vitest";
import { AvcStream } from "./avc";

const header = [0, 0, 0, 1, 0x67, 0x42, 0xc0, 0x2a, 0, 0, 1, 0x68, 0x80];
const idr = [0, 0, 0, 1, 0x65, 0x80, 1, 4, 0, 0, 3, 1];
const next = [0, 0, 1, 0x41, 0x80, 29];

describe("Android H.264 stream", () => {
  it("keeps configuration and slices together across every byte boundary", () => {
    const stream = new AvcStream();
    const secondSlice = [0, 0, 1, 0x65, 0x40, 8];
    const bytes = [...header, ...idr, ...secondSlice, ...next, ...next];
    const units = bytes.flatMap((b) => stream.push(Uint8Array.of(b)));
    expect(units).toEqual([
      { codec: "avc1.42c02a", key: true, data: Uint8Array.from([...header, ...idr, ...secondSlice]) },
      { codec: "avc1.42c02a", key: false, data: Uint8Array.from(next) },
    ]);
  });

  it("handles several pictures per read and a repeated parameter set", () => {
    const stream = new AvcStream();
    const frames = stream.push(Uint8Array.from([...header, ...idr, ...next, ...header, ...idr, ...next]));
    expect(frames.map((f) => f.key)).toEqual([true, false, true]);
    expect(frames[0]).toEqual(frames[2]);
  });

  it("rejects unsupported or unbounded input", () => {
    expect(() => new AvcStream().push(Uint8Array.from([...next, ...next]))).toThrow("Missing");
    expect(() => new AvcStream().push(new Uint8Array(4194305))).toThrow("large");
  });
});
