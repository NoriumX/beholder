import { expect, it } from "vitest";
import { useTraffic } from "../../store/traffic";
import { updateAgentCapture } from "./agentEvents";

it("tracks the device and package selected by an agent without reusing a different emulator name", () => {
  const state = useTraffic.getState();
  state.setTarget("first", "First device", "emulator");
  state.setPackage("second", "demo.previous");
  const event = { serial: "second", emulator: false, package: "demo.app", port: 3131 };
  updateAgentCapture(event);
  expect(useTraffic.getState()).toMatchObject({
    targetSerial: "second",
    targetName: null,
    targetKind: "device",
    packages: { second: "demo.app" },
  });
  updateAgentCapture({ ...event, port: null, package: null });
  expect(useTraffic.getState()).toMatchObject({
    targetSerial: "second",
    packages: { second: "demo.app" },
  });
});
