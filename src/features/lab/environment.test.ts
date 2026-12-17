import { describe, expect, it } from "vitest";
import { accountFields, accountState, belongsTo, environmentTitle, fromRecipe, guardPath, isSecretName, missingSecrets, recordPrompt, scenarioName, stored, suiteEnvironment, toRecipe } from "./environment";
import type { LabEnvironment } from "./types";

const env: LabEnvironment = {
  file: "environments/advisor-qa-mx.toml",
  app: "com.sfa.advisor",
  apk: "/apks/a.apk",
  sign_in: ".argent/e2e/sign-in.yaml",
  clear_data: true,
  secretsNeeded: ["U", "P"],
  role: "preseller",
};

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
    expect(environmentTitle(env.file)).toBe("Advisor QA MX");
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
    expect(belongsTo({ file: "matrices/a.toml", test: "t", environment: "advisor-qa-mx" }, env)).toBe(true);
    expect(belongsTo({ file: "matrices/a.toml", test: "t" }, env)).toBe(false);
  });

  it("turns a request path into a guard pattern", () => {
    expect(guardPath("/orders/58213?x=1")).toBe("/orders/*");
    expect(guardPath("/api/orders")).toBe("/api/orders");
    expect(guardPath("/")).toBe("/");
  });

  it("names a scenario after its test without clashing", () => {
    expect(scenarioName(".argent/e2e/advisor/create-order.yaml", [])).toBe("create-order");
    expect(scenarioName(".argent/e2e/test1.yaml", ["test1", "test1-2"])).toBe("test1-3");
  });

  it("writes a recording prompt that knows the environment", () => {
    const prompt = recordPrompt("/lab", ".argent/e2e/order.yaml", { ...env, sign_in: ".argent/e2e/sign-in.yaml" });
    expect(prompt).toContain(".argent/e2e/order.yaml in /lab");
    expect(prompt).toContain("starts already signed in");
    expect(recordPrompt("/lab", ".argent/e2e/sign-in.yaml", { ...env, sign_in: ".argent/e2e/sign-in.yaml", secrets: ["U"] })).toContain("{{secret:U}}");
  });
});
