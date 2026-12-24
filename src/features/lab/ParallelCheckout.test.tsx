import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { CheckoutRow } from "./ParallelCheckout";

it("targets stop by scenario and only marks a verified capture passed", () => {
  const props = { label: "Empty catalog", serial: "emulator-5642", stopping: false, stop: () => {} };
  const row = { serial: props.serial, phase: "Finished", status: "passed", receipts: 1, drafts: 0 } as const;
  expect(renderToStaticMarkup(<CheckoutRow {...props} busy />)).toContain('aria-label="Stop Empty catalog"');
  expect(renderToStaticMarkup(<CheckoutRow {...props} busy stopping />)).toContain("disabled");
  expect(renderToStaticMarkup(<CheckoutRow {...props} busy row={row} />)).toContain("Unverified");
  const result = renderToStaticMarkup(<CheckoutRow {...props} busy row={{ ...row, captured: 2 }} />);
  expect(result).toContain("Passed");
  expect(result).toContain("1 receipt · 0 SQLite rows");
  expect(result).not.toContain("Stop");
  expect(renderToStaticMarkup(<CheckoutRow {...props} busy row={{ ...row, status: "stopped" }} />)).toContain("Stopped");
});
