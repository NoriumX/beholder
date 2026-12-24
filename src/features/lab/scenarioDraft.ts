import { catalogId, compatibleActions, makeScenario, parameters, type CatalogAction, type CatalogModule, type CatalogScenario } from "./catalog";
import type { Recording } from "./caseDraft";

const vocabulary = [
  "open abri abrir abre abras", "cart carrito carro", "check verify assert validate confirm comprobar comproba comprueba verificar verifica verifiques validar valida revisar revisa confirmar confirma chequear chequea",
  "choose select elige elegi elegir elijas selecciona seleccionar", "delivery entrega envio", "draft borrador",
  "order pedido orden", "button boton", "total importe monto", "status estado", "quantity cantidad", "price precio",
  "go ir anda ve", "review revision resumen", "type enter ingresa ingresar escribi escribir", "continue continua continuar",
  "tap toca tocar pulsa presiona", "store tienda", "product producto", "visible shown appears aparezca muestre",
];
const synonyms = new Map(vocabulary.flatMap((line) => line.split(" ").map((word) => [word, line.split(" ")[0]] as const)));
const normalize = (s: string) => s.normalize("NFKD").replace(/\p{M}/gu, "").trim().toLowerCase();
const words = (s: string) => normalize(s).split(/[\s_-]+/).filter((word) =>
  word && !/^(?:a|an|the|that|is|equals?|to|of|please|el|la|los|las|un|una|al|del|de|que|sea|es|igual|este|por|favor)$/.test(word))
  .map((word) => synonyms.get(word) ?? word);

interface Issue {
  message: string;
  phrase?: string;
  options?: CatalogAction[];
  record?: boolean;
}

export interface ScenarioDraft {
  path: CatalogAction[];
  values: Record<string, string>;
  parts: string[];
  issue?: Issue;
}

function clauses(text: string) {
  const literals: string[] = [];
  const masked = text.trim().replace(/[.!]$/, "").replace(/"[^"\r\n]*"/g, (s) => "\0" + (literals.push(s) - 1) + "\0");
  if (masked.includes('"')) return [];
  return masked.split(/\s*(?:→|;|\r?\n|,(?!\d)|\.\s+)\s*|\s+(?:and|then|y|luego|después|despues)\s+/i)
    .map((part) => part.trim().replace(/^(?:(?:and|then|y|luego|después|despues)\s+)+/i, "")
      .replace(/\0(\d+)\0/g, (_, i) => literals[Number(i)]));
}

function match(module: CatalogModule, phrase: string) {
  const exact = module.actions.filter((a) => [a.id, a.name].some((s) => normalize(s) === normalize(phrase)));
  if (exact.length) return exact;
  const terms = words(phrase);
  if (!terms.length) return [];
  return module.actions.filter((a) => {
    const name = words(a.name);
    if (a.steps.some((step) => step.tap || step.type_var)) {
      return terms.length === name.length && terms.every((word, i) => word === name[i]);
    }
    if (name.includes("check")) name.push("visible");
    return terms.every((word) => name.includes(word)) && (terms.length > 1 || name.length === 1);
  });
}

export function describeScenario(module: CatalogModule, text: string, choices: string[] = []): ScenarioDraft {
  const path: CatalogAction[] = [];
  const values: Record<string, string> = Object.create(null);
  const parts = text.length <= 2048 && !text.includes("\0") ? clauses(text) : [];
  const stop = (message: string, extra?: Partial<Issue>): ScenarioDraft =>
    ({ path, values, parts, issue: { message, phrase: parts[path.length], ...extra } });
  if (!parts.length || parts.length > 64 || parts.some((s) => !s)) {
    return stop("Use 1–64 steps, complete quoted values and at most 2,048 characters.");
  }
  for (const part of parts) {
    const phrase = part.replace(/^(?:please|i want (?:you )?to|i need to|quiero (?:que )?|necesito (?:que )?|por favor)\s*/i, "");
    if (/\b(?:no|not|never|without|sin|nunca|except|unless|don['’]t|skip|evita|omiti)\b/i.test(phrase.replace(/"[^"]*"/g, ""))) {
      return stop("Negated steps need review. Describe a positive check that is already in the catalog.");
    }
    const literal = phrase.match(/(?:\s+|=)("[^"]*"|[$€£]?-?\d+(?:[.,]\d+)?%?)$/);
    const direct = module.actions.some((a) => [a.name, a.id].some((s) => normalize(s) === normalize(phrase)));
    const value = !direct && literal ? literal[1].replace(/^"|"$/g, "") : undefined;
    const label = value === undefined ? phrase : phrase.slice(0, literal?.index).replace(/\s*=\s*$/, "");
    const matched = match(module, label);
    const candidates = compatibleActions(module, path).filter((a) => matched.includes(a));
    if (!candidates.length) {
      if (matched.length) return stop("This action cannot follow the previous screen. Check the order or add the missing transition.");
      return stop("No matching catalog action. Rephrase the step or record a new interaction.", { record: value === undefined });
    }
    const action = candidates.length === 1 ? candidates[0] : candidates.find((a) => a.id === choices[path.length]);
    if (!action) return stop("Choose the action you meant.", { options: candidates });
    if (value !== undefined) {
      const keys = parameters([action]);
      if (!value.trim() || value.includes("{{")) return stop("Use a fixed, nonempty test value.");
      if (keys.length === 1) {
        const key = keys[0];
        if (values[key] !== undefined && values[key] !== value) return stop("The same parameter has two different values. Resolve the conflict.");
        values[key] = value;
      } else if (keys.length || !action.steps.some((s) => s.equals === value)) {
        return stop(keys.length ? "Several fields could take this value. Remove it and fill each field in the plan."
          : "This action has no matching expectation. Check its fixed value or choose another action.");
      }
    }
    path.push(action);
  }
  return { path, values, parts };
}

export function matchingScenarios(module: CatalogModule, path: CatalogAction[]) {
  return module.scenarios.filter((s) => s.actions.length === path.length && s.actions.every((id, i) => id === path[i].id));
}

export function reviewedScenario(module: CatalogModule, draft: ScenarioDraft, name: string, feature: string, requires: string,
  values: Record<string, string>, template?: CatalogScenario) {
  if (draft.issue || !draft.path.length) throw new Error("Resolve the plan first.");
  const matches = matchingScenarios(module, draft.path);
  if (matches.length && (!template || !matches.includes(template))) throw new Error("Choose which starting state and checks to reuse.");
  const scenario = makeScenario(module, draft.path, name, feature, requires, values);
  if ([name, feature, requires, ...Object.values(scenario.values)].some((s) => !s.trim() || s.includes("{{") || /[\r\n]/.test(s))) {
    throw new Error("Complete the starting state, name, feature and all test values.");
  }
  if (scenario.mode === "navigate" && (!(module.local ?? module.cockpit) || !module.block.length)) {
    throw new Error("Navigation requires configured services and blocked request paths.");
  }
  if (template?.expect) scenario.expect = template.expect;
  return scenario;
}

export function tapOptions(module: CatalogModule, recording: Recording, index: number) {
  if (recording.taps[index] !== null) return [];
  return (recording.tapCandidates?.[index] ?? []).filter((id) => id && !module.inspect_only.includes(id));
}

export function recordedAction(module: CatalogModule, recording: Recording, name: string, from: string, to: string, visible: string,
  choices: Record<number, string> = {}): CatalogAction {
  if (recording.app !== module.app || !recording.taps.length || !visible || !recording.finalCandidates?.includes(visible)) {
    throw new Error("Record taps on this app and select an observed final check.");
  }
  const taps = recording.taps.map((tap, index) => {
    const id = tap ?? choices[index];
    if (!id || module.inspect_only.includes(id) || (!tap && !tapOptions(module, recording, index).includes(id))) {
      throw new Error("Resolve each missing tap with an observed control or record again.");
    }
    return { visible: id, tap: true };
  });
  if (![name, from, to].every((s) => s.trim())) throw new Error("Name the action and both screens.");
  return { id: catalogId(name, module.actions.map((a) => a.id), "action"), name: name.trim(), from: from.trim(), to: to.trim(),
    steps: [...taps, { visible }] };
}
