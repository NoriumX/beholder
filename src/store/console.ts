import { create } from "zustand";
import { invoke } from "../lib/tauri";
import { countEntry, type ConsoleCounts } from "./console-types";
import type { AppFilter, ConsoleBatch, ConsoleColumns, ConsoleEntry, ConsoleEvent, LogFilter, LogLevel, LogLine, LogStatus, PaneMode } from "./console-types";
import { useTraffic } from "./traffic";

export interface ConsoleState {
  lines: ConsoleEntry[];
  counts: ConsoleCounts;
  status: LogStatus;
  paused: boolean;
  pausedDropCount: number;
  minLevel: LogLevel | null;
  tagQuery: string;
  regex: string;
  regexError: string | null;
  columns: ConsoleColumns;
  observedTags: string[];
  serial: string | null;
  device: string | null;
  session: number;
  running: boolean;
  appFilter: AppFilter | null;
  paneMode: PaneMode;
  setPaneMode: (mode: PaneMode) => void;
  shellOpen: boolean;
  toggleShell: () => void;
  setShellOpen: (open: boolean) => void;
  setPaused: (paused: boolean) => void;
  clear: () => void;
  setMinLevel: (level: LogLevel | null) => void;
  setTagQuery: (q: string) => void;
  setRegex: (r: string) => void;
  setColumns: (patch: Partial<ConsoleColumns>) => void;
  setAppFilter: (app: AppFilter | null) => void;
  follow: (serial: string, running?: boolean, device?: string | null) => void;
  start: (serial: string, buffers: string[], device?: string | null) => void;
  stop: () => void;
  receive: (batch: ConsoleBatch) => void;
  ingest: (events: ConsoleEvent[]) => void;
}

export const DEFAULT_RING_LINES = 10000;

function pushFilter() {
  const { appFilter } = useConsole.getState();
  const filter: LogFilter = {
    pid: appFilter?.pid ?? null,
    min_level: null,
    tags: [],
  };
  invoke("console_set_filter", { filter }).catch(() => {});
}

function ringCap(): number {
  return useTraffic.getState().uiConfig?.console?.ring_lines ?? DEFAULT_RING_LINES;
}

export const useConsole = create<ConsoleState>((set, get) => ({
  lines: [],
  counts: { lines: 0, errors: 0, warns: 0, crashes: 0 },
  status: "Stopped",
  paused: false,
  pausedDropCount: 0,
  minLevel: null,
  tagQuery: "",
  regex: "",
  regexError: null,
  columns: { time: false, level: true, tag: false, pid: false, tid: false },
  observedTags: [],
  serial: null,
  device: null,
  session: 0,
  running: false,
  appFilter: null,
  paneMode: "logs",
  setPaneMode: (mode) => set({ paneMode: mode }),
  shellOpen: false,
  toggleShell: () => set((s) => ({ shellOpen: !s.shellOpen })),
  setShellOpen: (open) => set({ shellOpen: open }),
  setPaused: (paused) =>
    set((s) => {
      if (paused === s.paused) return s;
      if (!paused && s.pausedDropCount > 0) {
        return {
          paused,
          lines: [...s.lines, { kind: "gap", dropped: s.pausedDropCount }],
          pausedDropCount: 0,
        };
      }
      return { paused, pausedDropCount: 0 };
    }),
  clear: () => set({ lines: [], counts: { lines: 0, errors: 0, warns: 0, crashes: 0 }, pausedDropCount: 0 }),
  setMinLevel: (level) => {
    set({ minLevel: level });
  },
  setTagQuery: (q) => {
    set({ tagQuery: q });
  },
  setRegex: (r) => {
    let regexError: string | null = null;
    if (r.length > 0) {
      try {
        new RegExp(r);
      } catch (e) {
        regexError = e instanceof Error ? e.message : String(e);
      }
    }
    set({ regex: r, regexError });
  },
  setColumns: (patch) => set((s) => ({ columns: { ...s.columns, ...patch } })),
  setAppFilter: (app) => {
    set({ appFilter: app });
    pushFilter();
  },
  follow: (serial, running, device = null) => {
    const previous = get();
    const same = previous.serial === serial && (device == null || previous.device == null || previous.device === device);
    set({ serial, device: device ?? (same ? previous.device : null), running: running ?? previous.running });
    if (previous.serial == null || same) return;
    get().clear();
    set({ observedTags: [] });
    if (get().appFilter) get().setAppFilter(null);
  },
  start: (serial, buffers, device) => {
    get().follow(serial, undefined, device);
    invoke("console_start", { serial, buffers }).catch(() => {});
  },
  stop: () => {
    invoke("console_stop").catch(() => {});
  },
  receive: ({ session, serial, events }) => {
    const current = get();
    if (session < current.session || (session === current.session && serial !== current.serial)) return;
    if (serial !== current.serial) current.follow(serial);
    set({ session });
    get().ingest(events);
  },
  ingest: (events) =>
    set((s) => {
      let status = s.status;
      let running = s.running;
      const appended: LogLine[] = [];
      let dropped = 0;
      for (const ev of events) {
        if ("Status" in ev) {
          status = ev.Status;
          running = ev.Status === "Streaming";
        } else if ("Line" in ev) {
          if (s.paused) dropped += 1;
          else appended.push(ev.Line);
        }
      }
      if (status === s.status && dropped === 0 && appended.length === 0) return s;
      if (s.paused) {
        return { status, running, pausedDropCount: s.pausedDropCount + dropped };
      }
      let lines = s.lines;
      let counts = s.counts;
      if (appended.length > 0) {
        counts = { ...s.counts };
        const cap = Math.max(0, ringCap());
        const dropped = Math.min(lines.length, Math.max(0, lines.length + appended.length - cap));
        for (let i = 0; i < dropped; i++) countEntry(counts, lines[i], -1);
        lines = lines.slice(dropped);
        for (let i = Math.max(0, appended.length - cap); i < appended.length; i++) {
          countEntry(counts, appended[i], 1);
          lines.push(appended[i]);
        }
      }
      let observedTags = s.observedTags;
      if (appended.length > 0) {
        const seen = new Set(s.observedTags);
        const next = s.observedTags.slice();
        let changed = false;
        for (const l of appended) {
          if (l.tag && !seen.has(l.tag)) {
            seen.add(l.tag);
            next.push(l.tag);
            changed = true;
          }
        }
        if (changed) observedTags = next;
      }
      return { status, running, lines, counts, observedTags };
    }),
}));
