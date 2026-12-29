export interface LabStep {
  index: number;
  kind: string;
  e2eTest?: string;
  test?: string;
  target?: string;
  tool?: string;
  message?: string;
  status: string;
  durationMs?: number;
  shutdown?: boolean;
  reason?: string;
  artifacts?: { screen?: string };
  shot?: string;
  mocks?: Record<string, string>;
  requests?: string[];
  screens?: string[];
  screenSegment?: number;
}

export interface RunContext {
  environment?: string;
  profile?: string;
  setupRevision?: string;
  sqlite?: {
    database: string;
    table: string;
    before: number | "missing" | null;
    after: number | "missing" | null;
  };
  testRevision: string | null;
  apk: string | null;
  activeBundle: string | null;
  appStart?: "warm" | "cold";
  bundleAfterLaunch?: string;
  fixture: string | null;
  layout: { width: number; height: number; densityDpi: number } | null;
  driver: { name: string; version: string | null };
}

interface DraftState {
  runId?: string;
  routing?: "order-events" | "draft-only";
  canIsolate?: boolean;
  revision: string;
  orders: number;
  outbox: number;
  pending: number;
  enqueued: number;
}

export interface BusinessCheck {
  layer: "UI" | "HTTP" | "SQLite" | "Events" | "SQL" | "Queue" | "Recovery";
  label: string;
  expected: string;
  observed: string | null;
  status: "passed" | "failed" | "missing";
}

export interface LabRun {
  resources?: {
    cpuPercent: number | null;
    peakRssBytes: number;
    latePercent?: number | null;
    observedMs: number;
    samples: number;
  };
  businessChecks?: BusinessCheck[];
  businessIncomplete?: boolean;
  canIsolateDraft?: boolean;
  folder?: string;
  attempt?: {
    id: string;
    profile: string;
    serial: string | null;
    startedAt: number;
    finishedAt: number;
    status: "passed" | "failed" | "stopped";
    error?: string;
    connectivity?: {
      previousNetwork: number | null;
      network: number;
      wifi: boolean;
      http: number;
      https: number;
    } | null;
  };
  runContext?: RunContext | null;
  runContexts?: { test: string; runContext: RunContext | null }[];
  revisionMatches?: boolean;
  failureClass?: "setup" | "product" | "driver" | "unknown";
  signIn?: string;
  ok: boolean;
  passed: number;
  failed: number;
  errored: number;
  skipped: number;
  startedAt: number;
  durationMs: number;
  device?: string;
  steps?: LabStep[];
  trafficTruncated?: boolean;
  vars?: Record<string, string>;
  guard?: string[];
  evidence?: { screen?: string[]; crashes?: string[] };
  androidOutbox?: {
    relaunched?: boolean;
    before: number | null;
    during: number | null;
    after: number | null;
    verified: boolean;
    error?: string | null;
  };
  delivery?: { verified: false; error: string } | {
    verified: true;
    before: number;
    committed: number;
    afterRetry?: number;
    afterRecovery?: number;
    recovery?: {
      workerExitCode?: number;
      receiverExitCode?: number;
      afterAck?: {
        receiverExitCode: number;
        rows: number;
        pending: number;
        acknowledged: number;
        interruptedLookups: number;
      };
      rowsAtExit: number;
      pendingAtExit: number;
      acknowledgedAtExit: number;
      acknowledgedAfter: number;
      recoveryWrites: number;
    };
    externalQueue: {
      pending: number;
      enqueued: number;
      acknowledged: number;
      retryWrites: number | null;
      retryAfterMs: number | null;
    };
    blockedAfterMs?: number;
    observedMs: number;
  };
  baseline?: {
    environment: string;
    fixture: string;
    versionName: string | null;
    verifiedAfter: boolean;
    serviceRevisions?: Record<string, string>;
    draft?: { before: DraftState; after: DraftState | null };
    androidConnectivity?: "simulated";
    simulation?: {
      path: string;
      verified: boolean;
      runId?: string;
      receiptId?: string | null;
      viaStatus?: boolean;
      pending?: number;
      accepted?: number;
      cancelled?: boolean;
    };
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

export interface LabColumn {
  environment: string;
  profile: string;
}

export interface LabColumnResult extends LabColumn {
  last: LabRun;
}

export interface LabRow {
  name: string;
  vars?: Record<string, LabValue>;
  last: LabRun | null;
  results?: LabColumnResult[];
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
  results?: LabColumnResult[];
  prerequisite?: string | null;
  vars?: LabVar[];
  app?: string | null;
  steps?: number;
  plan?: { kind: string; id: string | null }[];
  values?: LabTestValue[];
}

export interface LabRunning {
  runId?: number;
  column?: LabColumn | null;
  environment?: string | null;
  regression?: { id?: string };
  profile?: string;
  finishing?: boolean;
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
  trail?: string[];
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

export interface LabQueueColumn extends LabColumn {
  avd?: string | null;
  serial?: string;
  state: "waiting" | "starting" | "running" | "done";
  total: number;
  error?: string | null;
}

export interface LabQueue {
  startedAt: number;
  tests: string[];
  columns: LabQueueColumn[];
  stopped?: boolean;
  done?: boolean;
  endedAt?: number;
  error?: string;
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

export interface LabProfile {
  file: string;
  name?: string;
  role?: string;
  avd?: string;
  sign_in?: string;
  vars?: Record<string, string>;
}

export interface LabPlan {
  file: string;
  tests: string[];
  environments?: string[];
  profiles?: string[];
}

export interface LabEnvironment {
  routes?: string[];
  mocks?: string;
  file: string;
  name?: string;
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
  guard?: { local_only?: boolean; allow_writes?: boolean; requests?: LabGuardRequest[] };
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
  profiles?: LabProfile[];
  plans?: LabPlan[];
  secretsSet?: string[];
  problems: { file: string; error: string }[];
  running: LabRunning | null;
  runs?: LabRunning[];
  queue?: LabQueue | null;
}
