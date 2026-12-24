import { expect, it } from "vitest";
import { allowed, inspect } from "./audit.mjs";

it("collects call sites from syntax without executing the selected program", () => {
  const client = 'throw new Error("never run");\nfetch("/x", {method: "POST"});\n// api.post("other")\nfetch("/read");\napi.post("/x");';
  expect(inspect("test.ts", client, "client")).toEqual({ status: "review", lines: [2, 5] });
  expect(inspect("test.js", "await orders.insert(data)", "service")).toEqual({ status: "review", lines: [1] });
});

it("makes unsupported syntax and bounded scopes explicit", () => {
  expect(inspect("x.js", "fetch(url)", "client").status).toBe("unsupported");
  expect(inspect("x.ts", "write(", "client").status).toBe("syntax-error");
  expect(inspect("x.ts", "db.save();\n".repeat(51), "service").status).toBe("limit");
  for (const name of ["../file.ts", ".env.ts", "src/tokens.ts", "node_modules/mod/main.js", "build/x.ts", "out/x.js", "key.pem", "app.min.js"]) {
    expect(allowed(name)).toBe(false);
  }
  expect(allowed("src/orders.ts")).toBe(true);
});
