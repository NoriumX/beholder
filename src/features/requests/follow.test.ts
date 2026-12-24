import { describe, expect, it } from "vitest";
import { followTarget, newIdsSince, shouldUnfollow, UNFOLLOW_DISTANCE_PX } from "./follow";

describe("shouldUnfollow", () => {
  it("never unfollows on a programmatic scroll", () => {
    expect(shouldUnfollow({ distanceFromBottom: 500, follow: true, programmatic: true })).toBe(false);
    expect(shouldUnfollow({ distanceFromBottom: UNFOLLOW_DISTANCE_PX, follow: true, programmatic: true })).toBe(false);
  });

  it("unfollows on a user scroll at or beyond the threshold", () => {
    expect(shouldUnfollow({ distanceFromBottom: UNFOLLOW_DISTANCE_PX, follow: true, programmatic: false })).toBe(true);
    expect(shouldUnfollow({ distanceFromBottom: 500, follow: true, programmatic: false })).toBe(true);
  });

  it("keeps follow when a user scroll stays near the bottom", () => {
    expect(shouldUnfollow({ distanceFromBottom: UNFOLLOW_DISTANCE_PX - 1, follow: true, programmatic: false })).toBe(false);
    expect(shouldUnfollow({ distanceFromBottom: 0, follow: true, programmatic: false })).toBe(false);
  });

  it("keeps follow unchanged when not following", () => {
    expect(shouldUnfollow({ distanceFromBottom: 500, follow: false, programmatic: false })).toBe(false);
  });
});

describe("followTarget", () => {
  it("returns null for empty rows instead of -1", () => {
    expect(followTarget([])).toBe(null);
  });

  it("returns the last row index otherwise", () => {
    expect(followTarget([{}, {}, {}])).toBe(2);
    expect(followTarget([{}])).toBe(0);
  });
});

describe("newIdsSince", () => {
  it("returns ids after the previous last id", () => {
    expect(newIdsSince([1, 2, 3, 4], 2)).toEqual([3, 4]);
    expect(newIdsSince([1, 2], 2)).toEqual([]);
  });

  it("keeps working when the buffer is capped and length stays constant", () => {
    const before = [1, 2, 3];
    const after = [2, 3, 4];
    expect(after.length - before.length).toBe(0);
    expect(newIdsSince(after, before[before.length - 1])).toEqual([4]);
  });

  it("returns everything when the previous last id was evicted", () => {
    expect(newIdsSince([7, 8], 3)).toEqual([7, 8]);
  });

  it("returns everything with no previous id and nothing for empty order", () => {
    expect(newIdsSince([1, 2], null)).toEqual([1, 2]);
    expect(newIdsSince([], 5)).toEqual([]);
  });
});
