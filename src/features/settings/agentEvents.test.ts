import { expect, it } from "vitest";
import { useTraffic } from "../../store/traffic";
import { updateAgentCapture } from "./agentEvents";

it("tracks the device and package selected by an agent without reusing a different emulator name", () => {
  const state = useTraffic.getState();
  state.setTarget("first", "First device", "emulator");
  state.setTargetPackage("demo.previous");
  const event = { serial: "second", emulator: false, package: "demo.app", port: 3131 };
  updateAgentCapture(event);
  expect(useTraffic.getState()).toMatchObject({
    targetSerial: "second",
    targetName: null,
    targetKind: "device",
    targetPackage: "demo.app",
    captureOn: true,
    capturePort: 3131,
  });
  updateAgentCapture({ ...event, port: null, package: null });
  expect(useTraffic.getState()).toMatchObject({
    targetSerial: "second",
    targetPackage: "demo.app",
    captureOn: false,
    capturePort: null,
  });
});
