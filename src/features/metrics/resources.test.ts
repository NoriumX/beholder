import { expect, it } from "vitest";
import { imageSize } from "./resources";

it("reads original dimensions from retained prefixes and tolerates unknown or truncated input", () => {
  expect(imageSize("iVBORw0KGgoAAAANSUhEUgAAAgAAAAIA", "image/png")).toBe("512 × 512");
  expect(imageSize(btoa("GIF89a\x20\x00\x40\x00"), "image/gif")).toBe("32 × 64");
  expect(imageSize(btoa("\xff\xd8\xff\xc0\x00\x11\x08\x00\x40\x01\x00"), "image/jpeg")).toBe("256 × 64");
  expect(imageSize("invalid", "image/png")).toBeUndefined();
  expect(imageSize("iVBORw0K", "image/png")).toBeUndefined();
});
