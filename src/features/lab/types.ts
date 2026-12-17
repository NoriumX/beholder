export interface LabStep {
  index: number;
  kind: string;
  e2eTest?: string;
  test?: string;
  target?: string;
  message?: string;
  status: string;
  durationMs?: number;
  shutdown?: boolean;
  reason?: string;
  artifacts?: { screen?: string };
  requests?: string[];
}

export interface LabRun {
  ok: boolean;
  passed: number;
  failed: number;
  errored: number;
  skipped: number;
  startedAt: number;
  durationMs: number;
  device?: string;
  steps?: LabStep[];
  vars?: Record<string, string>;
  guard?: string[];
  evidence?: { screen?: string[]; crashes?: string[] };
  baseline?: {
    environment: string;
    fixture: string;
    versionName: string | null;
    verifiedAfter: boolean;
    androidConnectivity?: "simulated";
    simulation?: { path: string; verified: boolean };
  };
}

export interface LiveValue {
  live?: string;
  db?: string;
  sql?: string;
  request?: string;
  pick?: string;
}

export type LabValue = string | LiveValue;

export interface LabRow {
  name: string;
  vars?: Record<string, LabValue>;
  last: LabRun | null;
}

export interface LabRunOptions {
  avd?: string;
  apk?: string;
  app?: string;
  clear_data?: boolean;
  grant?: string[];
  setup?: string;
}

export interface LabMatrix {
  file: string;
  test: string;
  environment?: string;
  app?: string;
  prerequisite?: string;
  rows?: LabRow[];
}

export interface LabVar {
  name: string;
  default: string;
  secret: boolean;
}

export interface LabTestValue {
  name: string;
  kind: "var" | "secret" | "output" | "text";
  default: string;
  moving: boolean;
  uses: { step: number; role: "typed" | "picked" | "checked" | "passed" }[];
}

export interface LabTest {
  path: string;
  last: LabRun | null;
  prerequisite?: string | null;
  vars?: LabVar[];
  app?: string | null;
  steps?: number;
  plan?: { kind: string; id: string | null }[];
  values?: LabTestValue[];
}

export interface LabRunning {
  catalog?: string;
  matrix: string | null;
  test?: string | null;
  phase?: string;
  device?: string;
  serial?: string | null;
  exclusive?: boolean;
  stopped?: boolean;
  row: string;
  queue: string[];
  step: number;
  target?: string;
  startedAt: number;
  error?: string;
  done?: boolean;
  suite?: string | null;
  index?: number;
  total?: number;
  results?: { scenario: string; row: string; test?: string; group?: string | null; ok: boolean; skipped?: boolean; error: string | null }[];
  warnings?: string[];
  update?: string | null;
}

export interface LabGuardRequest {
  method: string;
  path: string;
  host?: string;
}

export interface LabSuite {
  file: string;
  scenarios: string[];
  environment?: string | null;
}

export interface LabEnvironment {
  routes?: string[];
  file: string;
  app: string;
  apk?: string;
  avd?: string;
  role?: string;
  vars?: Record<string, string>;
  sign_in?: string;
  clear_data?: boolean;
  grant?: string[];
  sync_clock?: boolean;
  quiet_device?: boolean;
  checkpoint?: boolean;
  capture?: boolean;
  wait_updates?: boolean;
  secrets?: string[];
  guard?: { allow_writes?: boolean; requests?: LabGuardRequest[] };
  secretsNeeded?: string[];
}

export interface LabReadyCheck {
  id: string;
  title: string;
  ok: boolean;
  detail: string;
}

export interface LabArgent {
  found: boolean;
  ok: boolean;
  version: string | null;
  minimum: string;
  command: string;
  output: string;
}

export interface Lab {
  dir: string;
  catalog?: import("./catalog").CatalogModule[];
  tests: LabTest[];
  matrices: LabMatrix[];
  environments?: LabEnvironment[];
  suites?: LabSuite[];
  secretsSet?: string[];
  problems: { file: string; error: string }[];
  running: LabRunning | null;
  runs?: LabRunning[];
}
