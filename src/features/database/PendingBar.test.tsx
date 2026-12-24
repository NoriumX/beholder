import { expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { PendingBar } from "./PendingBar";
import { OtherDeviceBar } from "./OtherDeviceBar";

const nothing = () => {};

function bar(connected: boolean) {
  return renderToStaticMarkup(
    <PendingBar
      writePanel="apply" setWritePanel={nothing} pendingWrites={[{ sql: "UPDATE orders SET total = 1", changes: 1, at: 1 }]}
      selectedDb="shop.db" pkg="com.demo.shop" device="Pixel 9" connected={connected} applying={false} pulling={false}
      error={null} onRevert={nothing} onApplyToDevice={nothing}
    />,
  );
}

const button = (html: string, name: string) => html.match(new RegExp(`<button[^>]*>(?:(?!</button>).)*${name}</button>`))?.[0] ?? "";

it("does not offer to apply or revert edits of an emulator that left its port", () => {
  for (const name of ["Apply to Pixel 9", "Apply changes", "Revert"]) {
    expect(button(bar(true), name), name).not.toContain('disabled=""');
    expect(button(bar(false), name), name).toContain('disabled=""');
  }
  expect(button(bar(false), "Review")).not.toContain('disabled=""');
});

it("only goes back to a device that can still take the edits", () => {
  const html = (onGoBack: (() => void) | null, restarted: boolean) => renderToStaticMarkup(
    <OtherDeviceBar device="Pixel 9" chosen="Pixel 9" dirty restarted={restarted} onGoBack={onGoBack} onDiscard={nothing} />,
  );
  expect(html(nothing, false)).toContain("Back to Pixel 9");
  expect(html(null, false)).toContain("which is not connected");
  expect(html(null, true)).toContain("which restarted");
  expect(html(null, true)).toContain("Discard edits");
});
