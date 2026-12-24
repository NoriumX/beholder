import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { BuildRow } from "./ApkTracks";
import type { ApkEntry } from "./apksFormat";
import type { DownloadPhase } from "./apksLocalState";

const apk: ApkEntry = {
  name: "app-v1.0.0-QA.apk",
  url: "https://example.dev/app.apk",
  version: "1.0.0",
  env: "QA",
  build: 1,
  flavor: "release",
  date: null,
  size_bytes: 10,
  last_modified: "Mon, 07 Jul 2026 09:12:44 GMT",
};

function row(state: DownloadPhase, serial: string): string {
  return renderToStaticMarkup(
    <BuildRow
      apk={apk}
      now={Date.now()}
      state={state}
      serial={serial}
      deviceSelected
      primary={false}
      onInstall={() => {}}
      onRevealLocal={() => {}}
      onDeleteLocal={() => {}}
    />,
  );
}

describe("BuildRow", () => {
  it("lets an installed build be installed again", () => {
    const html = row({ phase: "done", serial: "emulator-5554" }, "emulator-5554");
    expect(html).toContain("installed</span>");
    expect(html).toMatch(/<button(?![^>]* disabled="")[^>]*>.*Reinstall<\/button>/);
  });

  it("does not claim the build is installed on another device", () => {
    const html = row({ phase: "done", serial: "emulator-5554" }, "emulator-5556");
    expect(html).not.toContain("installed</span>");
    expect(html).not.toContain("Reinstall");
    expect(html).toContain("Install</button>");
  });
});
