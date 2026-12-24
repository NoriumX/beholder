import { describe, expect, it } from "vitest";
import { parseApk, sortApks, suggestName } from "./apkChoice";

const file = (name: string) => ({ name, path: `/apks/${name}`, size_bytes: 1 });

describe("apk choice", () => {
  it("reads app, version, env, build and date from the file name", () => {
    expect(parseApk(file("shop-v1.3.20-QA-build-1320-release-RN-from-26-11-2026.apk"))).toMatchObject({
      app: "shop",
      version: "1.3.20",
      env: "QA",
      build: 1320,
      date: "26-11-2026",
    });
    expect(parseApk(file("custom.apk"))).toMatchObject({ app: "custom", version: "" });
  });

  it("puts the newest version and build first", () => {
    const sorted = sortApks([
      file("shop-v1.3.7-QA-build-1307-release.apk"),
      file("shop-v1.3.20-QA-build-1320-release.apk"),
      file("shop-v1.3.18-QA-build-1318-release-RN-from-21-11-2026.apk"),
      file("shop-v1.3.18-QA-build-1319-release-RN-from-24-11-2026.apk"),
    ]);
    expect(sorted.map((a) => `${a.version}/${a.build}`)).toEqual(["1.3.20/1320", "1.3.18/1319", "1.3.18/1318", "1.3.7/1307"]);
  });

  it("suggests an environment name", () => {
    expect(suggestName(parseApk(file("shop-v1.3.20-QA-build-1320.apk")), "MX")).toBe("shop-qa-mx");
    expect(suggestName(null, "")).toBe("");
  });
});
