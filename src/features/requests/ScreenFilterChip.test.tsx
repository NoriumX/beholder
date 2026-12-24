import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { ScreenFilterChip } from "./ScreenFilterChip";

describe("ScreenFilterChip", () => {
  it("names the screen and is removable", () => {
    const html = renderToStaticMarkup(<ScreenFilterChip screen="CHECKOUT" onClear={() => {}} />);
    expect(html).toContain("Screen: CHECKOUT");
    expect(html).toContain('aria-label="Remove filter Screen: CHECKOUT"');
  });
});
