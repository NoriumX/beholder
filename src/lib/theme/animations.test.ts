import css from "../../styles/theme.css?raw";
import { describe, expect, it } from "vitest";

describe("panel entry animations", () => {
  it.each(["anim-slide-in-right", "anim-view-enter"])(
    "%s leaves no transform behind, so fixed menus inside are not clipped",
    (name) => {
      const rule = new RegExp(`\\.${name} \\{\\s*animation:[^;]*;`).exec(css)?.[0];
      expect(rule).toMatch(/ backwards;$/);
    },
  );
});
