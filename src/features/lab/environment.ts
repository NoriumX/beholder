import type { Lab, LabEnvironment, LabGuardRequest, LabMatrix, LabRunOptions, LabSuite } from "./types";

export const PERMISSIONS: { id: string; label: string }[] = [
  { id: "android.permission.ACCESS_FINE_LOCATION", label: "Precise location" },
  { id: "android.permission.ACCESS_COARSE_LOCATION", label: "Approximate location" },
  { id: "android.permission.ACCESS_BACKGROUND_LOCATION", label: "Background location" },
  { id: "android.permission.CAMERA", label: "Camera" },
  { id: "android.permission.POST_NOTIFICATIONS", label: "Notifications" },
];

export function environmentName(file: string): string {
  return file.replace(/^(environments|profiles|plans)\//, "").replace(/\.toml$/, "");
}

const SHORT_WORDS = new Set(["a", "all", "and", "for", "in", "new", "no", "not", "of", "old", "on", "the", "to"]);

export function fileTitle(file: string): string {
  return environmentName(file)
    .split(/[-_]/)
    .filter(Boolean)
    .map((w) => (w.length <= 3 && !SHORT_WORDS.has(w.toLowerCase()) ? w.toUpperCase() : w[0].toUpperCase() + w.slice(1)))
    .join(" ");
}

export function environmentTitle({ file, name }: { file: string; name?: string }): string {
  return name || fileTitle(file);
}

export function named<T extends { file: string; name?: string }>(value: T, title: string): T {
  const name = title.trim();
  return { ...value, name: name === fileTitle(value.file) ? undefined : name };
}

export type Named = Partial<Pick<Lab, "environments" | "profiles">>;

export function titleOf(lab: Named, file: string): string {
  return environmentTitle([...(lab.environments ?? []), ...(lab.profiles ?? [])].find((x) => x.file === file) ?? { file });
}

export function belongsTo(matrix: LabMatrix, env: LabEnvironment): boolean {
  return Boolean(matrix.environment) && environmentName(matrix.environment ?? "") === environmentName(env.file);
}

export function suiteEnvironment(suites: LabSuite[] = [], test: string): string | undefined {
  const holds = (scenario: string) => test === scenario || test.startsWith(`${scenario.replace(/\/$/, "")}/`);
  return suites.find((s) => s.environment && s.scenarios.some(holds))?.environment ?? undefined;
}

export function toRecipe(env: LabEnvironment): LabRunOptions {
  return { app: env.app, apk: env.apk, avd: env.avd, clear_data: env.clear_data, grant: env.grant, setup: env.sign_in };
}

export function fromRecipe(env: LabEnvironment, recipe: LabRunOptions): LabEnvironment {
  return { ...env, app: recipe.app || env.app, apk: recipe.apk, avd: recipe.avd, clear_data: recipe.clear_data, grant: recipe.grant, sign_in: recipe.setup };
}

export function stored(env: LabEnvironment): Omit<LabEnvironment, "file" | "secretsNeeded"> {
  const rest: Partial<LabEnvironment> = { ...env };
  delete rest.file;
  delete rest.secretsNeeded;
  return rest as Omit<LabEnvironment, "file" | "secretsNeeded">;
}

export function missingSecrets(env: LabEnvironment, set: string[] = []): string[] {
  return (env.secretsNeeded ?? []).filter((name) => !set.includes(name));
}

export function isSecretName(name: string): boolean {
  return /^[A-Z_][A-Z0-9_]*$/.test(name);
}

export function accountFields(env: Pick<LabEnvironment, "file" | "secrets" | "secretsNeeded">): string[] {
  const existing = [...(env.secretsNeeded ?? []), ...(env.secrets ?? [])].filter(isSecretName);
  const login = existing.find((s) => /_(USER|PASSWORD)$/.test(s));
  const fallback = environmentName(env.file).toUpperCase().replace(/-/g, "_");
  const prefix = login?.replace(/_(USER|PASSWORD)$/, "") ?? (isSecretName(fallback) ? fallback : `APP_${fallback}`);
  return [...new Set([`${prefix}_USER`, `${prefix}_PASSWORD`, ...existing])];
}

export function secretLabel(name: string): string {
  if (!isSecretName(name)) return "Custom secret";
  if (name.endsWith("_USER")) return `User ID · ${name}`;
  if (name.endsWith("_PASSWORD")) return `Password · ${name}`;
  return name;
}

export function accountState(env: Pick<LabEnvironment, "file" | "secrets" | "secretsNeeded">, saved: string[]) {
  const names = accountFields(env);
  const unsupported = !!env.secrets?.some((name) => !isSecretName(name));
  const isSaved = (name: string) => saved.includes(name);
  return { names, unsupported, canUnlink: unsupported && names.slice(0, 2).every(isSaved), complete: !unsupported && names.every(isSaved) };
}

export function guardPath(path: string): string {
  const parts = path.split("?")[0].split("/");
  const last = parts[parts.length - 1];
  if (parts.length > 2 && /\d|^[0-9a-f-]{16,}$/i.test(last)) parts[parts.length - 1] = "*";
  return parts.join("/") || "/";
}

export function scenarioName(test: string, taken: string[]): string {
  const base = (test.split("/").pop() ?? test).replace(/\.ya?ml$/, "").replace(/[^A-Za-z0-9_-]+/g, "-") || "scenario";
  let name = base;
  for (let i = 2; taken.includes(name); i++) name = `${base}-${i}`;
  return name;
}

export function recordPrompt(dir: string, test: string, env?: LabEnvironment): string {
  const app = env?.app ? ` of ${env.app}` : "";
  const secrets = (env?.secrets ?? []).filter(isSecretName).map((s) => `{{secret:${s}}}`).join(", ");
  const signIn = env?.sign_in && env.sign_in !== test ? ` It starts already signed in (${env.sign_in} runs first).` : secrets ? ` Use ${secrets} for the account.` : "";
  return `Use Argent to record the e2e test ${test} in ${dir} on the running Android emulator: walk the flow${app} once while recording, check each screen as it appears, and save it to that file.${signIn}`;
}

export function withMocks(env: LabEnvironment, on: boolean, groups: string[]): LabEnvironment {
  return { ...env, mocks: on ? (groups[0] ?? "") : undefined };
}

export function withServices(env: LabEnvironment, on: boolean, services: string[]): LabEnvironment {
  return { ...env, routes: on ? (services.length === 1 ? services : []) : undefined };
}

export function whoAnswers(env: LabEnvironment): string {
  const [mocks, local] = [env.mocks !== undefined, env.routes !== undefined];
  if (env.guard?.local_only) return "Only selected mocks and local services can answer. Other proxy requests are blocked.";
  if (!mocks && !local) return "Every request goes to the real server.";
  const first = mocks && local ? "Your mocks answer first, then the local service." : mocks ? "Your mocks answer first." : "The local service answers first.";
  return `${first} Everything else goes to the real server.`;
}

export function nameProblem(title: string, file: string | undefined, all: { file: string; name?: string }[] = []): string | undefined {
  const name = title.trim().toLowerCase();
  if (!name) return "Give it a name";
  if (all.some((x) => x.file !== file && environmentTitle(x).toLowerCase() === name)) return "That name is already used";
}

export function missingFrom(env: LabEnvironment): string | undefined {
  if (!env.app) return "Add the app package";
  if (env.mocks === "") return "Choose a group of mocks";
  if (env.routes?.length === 0) return "Choose a service";
}

const WRITES: LabGuardRequest[] = [
  { method: "PUT", path: "/*" },
  { method: "PATCH", path: "/*" },
  { method: "DELETE", path: "/*" },
  { method: "POST", path: "/*order*" },
];

const stopsOrders = ({ method, path, host }: LabGuardRequest) => !host && /^(post|\*)$/i.test(method) && /^\/?\*$|order|pedido|checkout/i.test(path);

export function protects(env: LabEnvironment): boolean {
  return !env.guard?.allow_writes && Boolean(env.guard?.requests?.some(stopsOrders));
}

export function refuses(env: LabEnvironment): string {
  const rules = [...(env.guard?.requests ?? [])].sort((a, b) => Number(stopsOrders(b)) - Number(stopsOrders(a))).map((r) => `${r.method} ${r.path}`);
  return rules.length > 3 ? `${rules.slice(0, 3).join(", ")} and ${rules.length - 3} more` : rules.join(", ");
}

export function ordersRule(env: LabEnvironment): string {
  if (env.guard?.local_only) return "Local only already blocks external proxy requests.";
  if (!protects(env)) return "A test can send real orders";
  const [mocks, local] = [env.mocks !== undefined, env.routes !== undefined];
  const first = mocks && local ? ", unless your mocks or the local service answer first" : mocks ? ", unless your mocks answer first" : local ? ", unless the local service answers first" : "";
  return `Refuses ${refuses(env)}${first}`;
}

export function withProtection(env: LabEnvironment, on: boolean): LabEnvironment {
  const rules = env.guard?.requests ?? [];
  const requests = rules.some(stopsOrders) ? rules : [...rules, ...WRITES.filter((w) => !rules.some((r) => !r.host && r.method === w.method && r.path === w.path))];
  return { ...env, guard: on ? { ...env.guard, requests, allow_writes: false } : { ...env.guard, allow_writes: true } };
}

export function newEnvironment(app: string, base?: LabEnvironment): LabEnvironment {
  const start = base ? { ...base, name: undefined, role: undefined, mocks: undefined, routes: undefined, secrets: base.secrets?.filter(isSecretName) } : { sync_clock: true };
  return withProtection({ ...start, file: "", app, capture: true }, true);
}
