import { readFileSync, statSync, writeFileSync } from "node:fs";

const limit = 12 * 1024 * 1024;

function read(path, size) {
  const file = statSync(path);
  if (!file.isFile() || file.size > size) throw new Error("Invalid input file or size.");
  return readFileSync(path);
}

export function pack(trace, context, pictures, load = read) {
  if (trace?.version !== 1 || !trace.plan || !Array.isArray(trace.attempts)) throw new Error("Expected a v1 trace with a plan.");
  const { build, fixture, layout, locale, masks } = context;
  if (![build, fixture, layout, locale].every((s) => typeof s === "string" && s.trim())) throw new Error("Incomplete context.");
  const seen = new Set();
  let remaining = limit;
  const frames = pictures.map((input) => {
    const match = /^([1-9]\d*)=(.+)$/.exec(input);
    const step = Number(match?.[1]);
    if (!match || seen.has(step) || !trace.attempts[step - 1]?.observations?.length) throw new Error("Expected a unique observed step for each PNG.");
    seen.add(step);
    const data = load(match[2], Math.min(remaining, 3 * 1024 * 1024));
    if (data.subarray(0, 8).toString("hex") !== "89504e470d0a1a0a") throw new Error("Expected a PNG.");
    const png = data.toString("base64");
    remaining -= png.length;
    return { step, state: "after", png };
  });
  const document = JSON.stringify({ version: 1, build, fixture, layout, locale, masks, trace, frames });
  if (Buffer.byteLength(document) > limit) throw new Error("Review exceeds 12 MiB.");
  return document;
}

if (import.meta.main) {
  try {
    const [recording, metadata, out, ...frames] = process.argv.slice(2);
    if (!out?.endsWith(".json")) throw new Error("Usage: pack.mjs trace.json context.json output.json [1=frame.png ...]");
    const parse = (path) => JSON.parse(read(path, 4 * 1024 * 1024), (_, v) => {
      if (typeof v === "number" && !Number.isSafeInteger(v)) throw new Error("Unsafe review number.");
      return v;
    });
    const document = pack(parse(recording), parse(metadata), frames);
    writeFileSync(out, document, { flag: "wx", mode: 0o600 });
  } catch (error) {
    console.error(error.code || error instanceof SyntaxError ? "Cannot read the inputs or create a new file." : error.message);
    process.exitCode = 1;
  }
}
