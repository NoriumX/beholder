import { expect, it, vi } from "vitest";
import { pack } from "./pack.mjs";

const trace = { version: 1, plan: {}, attempts: [{ observations: [{}] }] };
const context = { build: "a", fixture: "b", layout: "phone", locale: "en", paths: ["ignored.png"] };

it("reads only frames selected by the caller and never follows paths in the inputs", () => {
  const load = vi.fn(() => Buffer.from("89504e470d0a1a0a", "hex"));
  const bundle = JSON.parse(pack(trace, context, ["1=visible.png"], load));
  expect(load).toHaveBeenCalledTimes(1);
  expect(load.mock.calls[0][0]).toBe("visible.png");
  expect(bundle.paths).toBeUndefined();
  expect(bundle.frames).toEqual([{ step: 1, state: "after", png: "iVBORw0KGgo=" }]);
  expect(() => pack(trace, context, ["2=missing.png"], load)).toThrow(/unique/);
  expect(() => pack(trace, context, ["1=a", "1=b"], load)).toThrow(/unique/);
  expect(() => pack(trace, context, ["1=a"], () => Buffer.from("wrong"))).toThrow(/PNG/);
});
