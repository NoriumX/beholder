export type ElementKind = "testId" | "desc" | "text";

export interface ScreenElement {
  id: string;
  kind: ElementKind;
  taps: number;
  bounds: [number, number, number, number] | null;
}

export interface Screen {
  name: string;
  navigator: string | null;
  visits: number;
  firstSeen: number;
  lastSeen: number;
  elements: ScreenElement[];
  readOnlyIds?: string[];
  unresolved?: [number, number][];
}

export interface TransitionVia {
  element: string;
  count: number;
}

export interface Transition {
  from: string;
  to: string;
  count: number;
  declared: boolean;
  via: TransitionVia[];
}

export interface Session {
  id: number;
  startedAt: number;
  endedAt: number;
  device: string;
  newScreens: number;
  newTaps: number;
}

export interface ScreenMap {
  version: 2;
  app: string;
  generatedAt: number;
  screens: Screen[];
  transitions: Transition[];
  sessions: Session[];
}

export interface ScreenMapStatus {
  map: ScreenMap;
  projectError: string | null;
  steps: Record<string, string[]>;
  arrivals: Record<string, { from: string; tap: string | null }>;
  live: boolean;
  sessionStartedAt: number | null;
  tapError: string | null;
  signalWarning: string | null;
}

export interface AppSummary {
  app: string;
  screens: number;
  transitions: number;
  elements: number;
  sessions: number;
  lastSeen: number;
  live: boolean;
  shots: string[];
}

export interface SessionRow {
  app: string;
  id: number;
  startedAt: number;
  endedAt: number;
  device: string;
  newScreens: number;
  newTaps: number;
}

export interface ScreenMapApps {
  apps: AppSummary[];
  sessions: SessionRow[];
}

export type MapFilter = "all" | "unvisited" | "new";
