import type { LocalApk } from "../apks/apksLocalState";

export interface ApkChoice {
  path: string;
  name: string;
  app: string;
  version: string;
  env: string;
  build: number | null;
  date: string | null;
}

const PATTERN = /^(.+?)-v(\d+(?:\.\d+)*)-([A-Za-z]+)(?:-build-(\d+))?.*?(?:-from-(\d{2}-\d{2}-\d{4}))?\.apk$/;

export function parseApk(file: LocalApk): ApkChoice {
  const m = PATTERN.exec(file.name);
  if (!m) return { path: file.path, name: file.name, app: file.name.replace(/\.apk$/, ""), version: "", env: "", build: null, date: null };
  return { path: file.path, name: file.name, app: m[1], version: m[2], env: m[3].toUpperCase(), build: m[4] ? Number(m[4]) : null, date: m[5] ?? null };
}

function versionKey(version: string): number[] {
  return version.split(".").map(Number);
}

export function sortApks(files: LocalApk[]): ApkChoice[] {
  return files.map(parseApk).sort((a, b) => {
    const [x, y] = [versionKey(a.version), versionKey(b.version)];
    for (let i = 0; i < Math.max(x.length, y.length); i++) {
      const d = (y[i] ?? 0) - (x[i] ?? 0);
      if (d) return d;
    }
    return (b.build ?? 0) - (a.build ?? 0) || a.name.localeCompare(b.name);
  });
}

export function suggestName(choice: ApkChoice | null, country: string): string {
  const parts = [choice?.app, choice?.env, country].filter(Boolean).map((p) => (p as string).toLowerCase());
  return parts.join("-").replace(/[^a-z0-9_-]+/g, "-");
}
