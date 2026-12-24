import type { Emulator, Frame, Tile } from "./canvas";

export const demoDevices: Emulator[] = [
  { serial: "emulator-5554", transport: "1", model: "Pixel 6" },
  { serial: "emulator-5556", transport: "2", model: "Pixel 6" },
];

export function demoFrame(tile: Tile): Frame {
  const ok = tile.transport === "1";
  const marker = ok ? "ALPHA" : "BETA";
  const price = ok ? 100 : 50;
  const error = ok ? null : "Expected Price 100. Found Price 50.";
  const screen = `<svg xmlns="http://www.w3.org/2000/svg" width="360" height="800" viewBox="0 0 360 800">
    <rect width="360" height="800" fill="#f1f5fa"/>
    <g font-family="system-ui,sans-serif" fill="#1c2a3d">
      <text x="24" y="30" font-size="13" font-weight="600">10:42</text>
      <rect x="302" y="20" width="27" height="10" rx="2" fill="#1c2a3d"/>
      <text x="28" y="128" font-size="14" letter-spacing="2" fill="#496078">CATALOG / ${marker}</text>
      <text x="28" y="182" font-size="34" font-weight="600">Price lookup</text>
      <text x="28" y="236" font-size="18">Item 042 · Expected 100</text>
      <text x="28" y="305" font-size="30" font-weight="500">Price ${price}</text>
      <rect x="28" y="344" width="304" height="52" rx="8" fill="#2853b1"/>
      <text x="180" y="377" text-anchor="middle" font-size="17" fill="white">Check price</text>
      <rect x="118" y="781" width="124" height="5" rx="3" fill="#1c2a3d"/>
    </g></svg>`;
  return {
    capturedAt: Date.now(), width: 720, height: 1600, build: "Android 36 · Demo",
    src: "data:image/svg+xml," + encodeURIComponent(screen),
    run: {
      serial: tile.serial, startedAt: tile.since + 1, test: "tests/Price lookup.yaml", row: marker, matrix: null,
      queue: [], step: 2, target: "Price 100", done: true,
      results: [{ scenario: "Price lookup", row: marker, ok, error }],
    },
    requests: [{
      id: Number(tile.transport), startedAt: tile.since + 2, method: "GET", host: "catalog.local",
      path: "/lookup/" + marker, status: 200, failed: false, duration: ok ? 36 : 42,
    }],
  };
}
