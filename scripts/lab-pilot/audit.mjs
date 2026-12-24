import { execFileSync } from "node:child_process";
import { readFileSync, realpathSync, statSync, writeFileSync } from "node:fs";
import { basename, dirname, relative, resolve } from "node:path";
import ts from "typescript";

export function inspect(name, source, role) {
  const file = ts.createSourceFile(name, source, ts.ScriptTarget.Latest, true);
  if (file.parseDiagnostics.length) return { status: "syntax-error", lines: [] };
  const lines = new Set();
  function visit(node) {
    if (ts.isCallExpression(node)) {
      const call = node.expression;
      const method = ts.isPropertyAccessExpression(call) ? call.name.text : "";
      const options = node.arguments[1];
      const post = ts.isIdentifier(call) && call.text === "fetch" && options && ts.isObjectLiteralExpression(options) &&
        options.properties.some((p) => ts.isPropertyAssignment(p) && (ts.isIdentifier(p.name) || ts.isStringLiteral(p.name))
          && p.name.text === "method" && ts.isStringLiteral(p.initializer) && p.initializer.text.toUpperCase() === "POST");
      if (role === "client" ? post || method === "post" : ["insert", "create", "save", "push"].includes(method)) {
        lines.add(file.getLineAndCharacterOfPosition(node.getStart(file)).line + 1);
      }
    }
    ts.forEachChild(node, visit);
  }
  visit(file);
  if (lines.size > 50) return { status: "limit", lines: [] };
  return { status: lines.size ? "review" : "unsupported", lines: [...lines] };
}

export function allowed(path) {
  return /\.[cm]?[jt]sx?$/i.test(path) && !/[\\:\p{Cc}\p{Cf}]/u.test(path) &&
    !/(^|\/)(\.|node_modules\/|vendor\/|target\/|dist\/|build\/|coverage\/|out\/)/i.test(path) &&
    !/(secret|credential|password|token|private[-_.]?key|\.min\.|\.d\.ts$|(^|[/.\-_])env[/.\-_])/i.test(path);
}

function scan(path, role) {
  const absolute = resolve(path);
  if (realpathSync(absolute) !== absolute) throw new Error();
  const git = (...args) => execFileSync("git", ["--no-optional-locks", "--literal-pathspecs", "-c", "core.fsmonitor=false", ...args], {
    cwd: dirname(absolute), timeout: 5000, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"],
    env: { PATH: process.env.PATH, GIT_NO_LAZY_FETCH: "1", GIT_ALLOW_PROTOCOL: "", GIT_TERMINAL_PROMPT: "0" },
  }).trim();
  const root = git("rev-parse", "--show-toplevel");
  const file = relative(root, absolute);
  if (!allowed(file) || file.length > 256) throw new Error();
  const info = statSync(absolute);
  if (!info.isFile() || info.size > 256 * 1024) throw new Error();
  const revision = git("rev-parse", "--verify", "HEAD");
  const entry = git("ls-tree", revision, "--", basename(file));
  const source = readFileSync(absolute, "utf8");
  const hash = git("hash-object", "--no-filters", "--", basename(file));
  if (source !== readFileSync(absolute, "utf8")) throw new Error();
  return { file, revision, changed: !entry.includes("blob " + hash + "\t"), ...inspect(file, source, role) };
}

if (import.meta.main) {
  try {
    const [client, service, output] = process.argv.slice(2);
    if (!output?.endsWith(".json")) throw new Error();
    const report = { version: 1, parser: ts.version, client: scan(client, "client"), service: scan(service, "service") };
    writeFileSync(output, JSON.stringify(report), { flag: "wx", mode: 0o600 });
    if ([report.client, report.service].some((s) => s.status !== "review")) process.exitCode = 2;
  } catch {
    console.error("Select two eligible JS or TS files in local Git checkouts and a new JSON output path.");
    process.exitCode = 3;
  }
}
