import { describe, expect, it } from "vitest";
import { accountFields, accountState, belongsTo, environmentTitle, fromRecipe, guardPath, isSecretName, missingFrom, missingSecrets, named, nameProblem, newEnvironment, ordersRule, protects, recordPrompt, refuses, scenarioName, stored, suiteEnvironment, toRecipe, whoAnswers, withMocks, withProtection, withServices } from "./environment";
import type { LabEnvironment } from "./types";

const env: LabEnvironment = {
  file: "environments/shop-qa-mx.toml",
  app: "com.example.shop",
  apk: "/apks/a.apk",
  sign_in: ".argent/e2e/sign-in.yaml",
  clear_data: true,
  secretsNeeded: ["U", "P"],
  role: "preseller",
};

describe("environments made from the new Lab", () => {
  it("start protected, with the rules of the environment they copy", () => {
    const own = [{ method: "POST", path: "/pedidos" }];
    const base = { ...env, guard: { allow_writes: true, requests: own }, mocks: "Errors", routes: ["orders"] };
    const next = newEnvironment("com.example.shop", base);
    expect(next.guard).toEqual({ allow_writes: false, requests: own });
    expect([next.file, next.sign_in, next.mocks, next.routes, protects(next)]).toEqual(["", env.sign_in, undefined, undefined, true]);
    expect(newEnvironment("com.example.shop").guard?.requests).toContainEqual({ method: "POST", path: "/*order*" });
  });

  it("only count as protected when a rule is really in force", () => {
    expect([protects(env), protects({ ...env, guard: { allow_writes: false } })]).toEqual([false, false]);
    const open = withProtection(withProtection(env, true), false);
    expect([protects(open), open.guard?.requests?.length]).toEqual([false, 4]);
    expect(protects(withProtection(open, true))).toBe(true);
  });

  it("never promise to block orders with rules about something else", () => {
    const rule = { method: "*", path: "/telemetry/*" };
    const base = { ...env, routes: ["orders"], secrets: ["SHOP_USER", "123"], guard: { allow_writes: false, requests: [rule] } };
    expect([protects(base), protects({ ...base, guard: { requests: [{ method: "POST", path: "/orders", host: "old.example.com" }] } })]).toEqual([false, false]);
    const next = newEnvironment("com.example.shop", base);
    expect([protects(next), next.guard?.requests?.length, next.secrets]).toEqual([true, 5, ["SHOP_USER"]]);
    expect(refuses(next)).toBe("POST /*order*, * /telemetry/*, PUT /* and 2 more");
  });

  it("keep the local service when the mocks change, and the other way around", () => {
    const both = { ...env, mocks: "Errors", routes: ["orders"] };
    expect(withMocks(both, false, ["Errors"])).toEqual({ ...env, mocks: undefined, routes: ["orders"] });
    expect(withServices(both, false, ["orders"])).toEqual({ ...env, mocks: "Errors", routes: undefined });
    expect([withMocks(env, true, ["Errors", "Late"]).mocks, withMocks(env, true, []).mocks]).toEqual(["Errors", ""]);
    expect([withServices(env, true, ["orders"]).routes, withServices(env, true, ["orders", "cart"]).routes]).toEqual([["orders"], []]);
  });

  it("need a name that no other one shows", () => {
    const all = [env, { file: "environments/b.toml", name: "Without stock" }];
    expect(nameProblem("  ", undefined, all)).toBe("Give it a name");
    expect(nameProblem("shop qa mx", undefined, all)).toBe("That name is already used");
    expect(nameProblem("Without stock ", env.file, all)).toBe("That name is already used");
    expect(nameProblem("Shop QA MX", env.file, all)).toBeUndefined();
  });

  it("say what they still need before they can be saved", () => {
    expect(missingFrom({ ...env, app: "" })).toBe("Add the app package");
    expect(missingFrom({ ...env, mocks: "" })).toBe("Choose a group of mocks");
    expect(missingFrom({ ...env, routes: [] })).toBe("Choose a service");
    expect(missingFrom({ ...env, mocks: "Errors", routes: ["orders"] })).toBeUndefined();
  });

  it("say that mocks and the local service answer orders even when they are blocked", () => {
    const blocked = { ...env, guard: { requests: [{ method: "POST", path: "/*order*" }] } };
    expect(ordersRule({ ...env, guard: { allow_writes: true } })).toBe("A test can send real orders");
    expect(ordersRule(blocked)).toBe("Refuses POST /*order*");
    expect(ordersRule({ ...blocked, mocks: "Errors" })).toBe("Refuses POST /*order*, unless your mocks answer first");
    expect(ordersRule({ ...blocked, routes: ["a"] })).toBe("Refuses POST /*order*, unless the local service answers first");
    expect(ordersRule({ ...blocked, mocks: "Errors", routes: ["a"] })).toBe("Refuses POST /*order*, unless your mocks or the local service answer first");
  });

  it("say who answers the app", () => {
    expect(whoAnswers(env)).toBe("Every request goes to the real server.");
    expect(whoAnswers({ ...env, routes: ["orders"] })).toBe("The local service answers first. Everything else goes to the real server.");
    expect(whoAnswers({ ...env, routes: ["orders"], mocks: "Errors" })).toBe("Your mocks answer first, then the local service. Everything else goes to the real server.");
  });
});

describe("environment helpers", () => {
  it("suggests separate login fields and keeps existing account references", () => {
    expect(accountFields({ file: "environments/shop-qa.toml" })).toEqual(["SHOP_QA_USER", "SHOP_QA_PASSWORD"]);
    expect(accountFields({ ...env, secrets: ["SALES_USER", "SALES_PASSWORD", "API_KEY"] })).toEqual(["SALES_USER", "SALES_PASSWORD", "U", "P", "API_KEY"]);
    expect(accountFields({ ...env, secretsNeeded: ["WORK_PASSWORD"] })).toEqual(["WORK_USER", "WORK_PASSWORD"]);
  });

  it("does not treat employee numbers as new key names or include them in recording prompts", () => {
    expect(isSecretName("123456")).toBe(false);
    expect(isSecretName("1USER")).toBe(false);
    expect(accountFields({ file: "qa", secrets: ["123456"] })).toEqual(["QA_USER", "QA_PASSWORD"]);
    expect(isSecretName("QA_LOGIN_2")).toBe(true);
    expect(recordPrompt("/lab", "test", { ...env, sign_in: undefined, secrets: ["123456"] })).not.toContain("123456");
  });

  it("runs a test in the environment of the suite that lists its folder", () => {
    const suites = [
      { file: "suites/smoke.toml", scenarios: ["e2e/cart"] },
      { file: "suites/cart.toml", scenarios: ["e2e/cart/"], environment: "environments/qa.toml" },
    ];
    expect(suiteEnvironment(suites, "e2e/cart/10-open.yaml")).toBe("environments/qa.toml");
    expect(suiteEnvironment(suites, "e2e/cart-old/10-open.yaml")).toBeUndefined();
    expect(suiteEnvironment(undefined, "e2e/cart/10-open.yaml")).toBeUndefined();
  });

  it("titles an environment from its file name", () => {
    expect(environmentTitle(env)).toBe("Shop QA MX");
    expect(environmentTitle({ file: "environments/shop-no-products.toml" })).toBe("Shop No Products");
  });

  it("takes a new name without touching the file, and forgets one that says the same", () => {
    const renamed = named(env, "  Shop without stock ");
    expect([environmentTitle(renamed), renamed.file]).toEqual(["Shop without stock", env.file]);
    expect(named(renamed, "Shop QA MX").name).toBeUndefined();
    expect(newEnvironment("com.example.shop", renamed).name).toBeUndefined();
  });

  it("keeps setup incomplete until numeric references are explicitly unlinked", () => {
    const legacy = { file: "qa", secrets: ["123456", "QA_PIN"] };
    const saved = ["QA_USER", "QA_PASSWORD", "QA_PIN"];
    expect(accountState(legacy, ["QA_USER"])).toMatchObject({ canUnlink: false, complete: false });
    const state = accountState(legacy, saved);
    expect(state).toMatchObject({ unsupported: true, canUnlink: true, complete: false, names: saved });
    const fixed = { ...legacy, secrets: state.names };
    expect(accountState(fixed, saved.slice(0, 2)).complete).toBe(false);
    expect(accountState(fixed, saved).complete).toBe(true);
  });

  it("maps the sign-in scenario to the run recipe and back", () => {
    const recipe = toRecipe(env);
    expect(recipe.setup).toBe(".argent/e2e/sign-in.yaml");
    const next = fromRecipe(env, { ...recipe, setup: undefined, clear_data: false });
    expect(next.sign_in).toBeUndefined();
    expect(next.clear_data).toBe(false);
    expect(next.role).toBe("preseller");
  });

  it("drops read-only fields before saving", () => {
    expect(stored(env)).not.toHaveProperty("file");
    expect(stored(env)).not.toHaveProperty("secretsNeeded");
  });

  it("lists secrets that are not set", () => {
    expect(missingSecrets(env, ["U"])).toEqual(["P"]);
  });

  it("matches matrices by environment name", () => {
    expect(belongsTo({ file: "matrices/a.toml", test: "t", environment: "shop-qa-mx" }, env)).toBe(true);
    expect(belongsTo({ file: "matrices/a.toml", test: "t" }, env)).toBe(false);
  });

  it("turns a request path into a guard pattern", () => {
    expect(guardPath("/orders/58213?x=1")).toBe("/orders/*");
    expect(guardPath("/api/orders")).toBe("/api/orders");
    expect(guardPath("/")).toBe("/");
  });

  it("names a scenario after its test without clashing", () => {
    expect(scenarioName(".argent/e2e/shop/create-order.yaml", [])).toBe("create-order");
    expect(scenarioName(".argent/e2e/test1.yaml", ["test1", "test1-2"])).toBe("test1-3");
  });

  it("writes a recording prompt that knows the environment", () => {
    const prompt = recordPrompt("/lab", ".argent/e2e/order.yaml", { ...env, sign_in: ".argent/e2e/sign-in.yaml" });
    expect(prompt).toContain(".argent/e2e/order.yaml in /lab");
    expect(prompt).toContain("starts already signed in");
    expect(recordPrompt("/lab", ".argent/e2e/sign-in.yaml", { ...env, sign_in: ".argent/e2e/sign-in.yaml", secrets: ["U"] })).toContain("{{secret:U}}");
  });
});

it("keeps local-only routing when order rules change", () => {
  const local = withProtection({ ...env, guard: { local_only: true } }, false);
  expect(whoAnswers(local)).toContain("Other proxy requests are blocked");
  expect(ordersRule(local)).toContain("Local only");
  expect(stored(local)).toMatchObject({ guard: { local_only: true } });
});
