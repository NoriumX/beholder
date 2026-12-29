import { useEffect, useRef, useState } from "react";
import clsx from "clsx";
import { AlertCircle, ArrowRight, Check, Loader2, Play, RotateCcw, X } from "lucide-react";
import { resolveEmulator } from "./provision";
import { invoke } from "../../lib/tauri";
import { useTraffic } from "../../store/traffic";
import { useInvalidateDevices } from "../../queries/devices";
import { useDeviceSessions } from "../../queries/deviceSessions";
import { captureOpened, startCapture } from "../capture/startCapture";
import { spaced } from "../capture/deviceTabs";
import { Button } from "../../components/ui/Button";
import { ErrorBox } from "../../components/ui/ErrorBox";

type StepStatus = "pending" | "active" | "done" | "error";

const STEP_CREATE = 0;
const STEP_BOOT = 1;
const STEP_CAPTURE = 2;
const STEP_DONE = 3;

const BOOT_STEP_LABELS = ["Emulator created", "Booting emulator", "Starting capture", "Capturing"];

export function OnboardingPanel({
  avdName,
  createdNew,
  onCancel,
}: {
  avdName: string;
  createdNew: boolean;
  onCancel: () => void;
}) {
  const setActiveView = useTraffic((s) => s.setActiveView);
  const [statuses, setStatuses] = useState<StepStatus[]>(() =>
    createdNew ? ["done", "active", "pending", "pending"] : ["pending", "active", "pending", "pending"],
  );
  const [error, setError] = useState<string | null>(null);
  const [detail, setDetail] = useState<string>("waiting for the emulator to appear in adb");
  const [elapsed, setElapsed] = useState(0);
  const [port, setPort] = useState<number | null>(null);
  const [waiting, setWaiting] = useState(false);
  const refreshDevices = useInvalidateDevices();
  const captured = useDeviceSessions().some((s) => s.capturing && s.device === avdName);
  const serialRef = useRef<string | null>(null);
  const runningRef = useRef(false);

  useEffect(() => {
    if (statuses[STEP_BOOT] !== "active") return;
    setElapsed(0);
    const t = setInterval(() => setElapsed((e) => e + 1), 1000);
    return () => clearInterval(t);
  }, [statuses]);

  useEffect(() => {
    runFrom(STEP_BOOT);
  }, []);

  useEffect(() => {
    if (waiting && captured) onCancel();
  }, [waiting, captured, onCancel]);

  async function setStatus(idx: number, status: StepStatus) {
    setStatuses((prev) => {
      const next = [...prev];
      next[idx] = status;
      return next;
    });
  }

  function choose() {
    const { setAllDevices, setTarget } = useTraffic.getState();
    setAllDevices(false);
    setTarget(serialRef.current, avdName, "emulator");
  }

  async function runFrom(step: number, asked = false) {
    if (runningRef.current) return;
    runningRef.current = true;
    setError(null);
    try {
      if (step === STEP_BOOT) {
        setStatus(STEP_BOOT, "active");
        setDetail("waiting for the emulator to appear in adb");
        const serial = await resolveEmulator(avdName);
        serialRef.current = serial;
        setDetail("waiting for Android to finish booting (this takes 30-60s)");
        await invoke("wait_booted", { serial });
        await refreshDevices();
        const { onboarding, setOnboarding } = useTraffic.getState();
        if (onboarding?.avdName === avdName) setOnboarding({ ...onboarding, booted: true });
        setStatus(STEP_BOOT, "done");
        step = STEP_CAPTURE;
      }
      if (step === STEP_CAPTURE) {
        setStatus(STEP_CAPTURE, "active");
        setDetail("installing CA certificate and starting the proxy");
        const serial = serialRef.current;
        if (!serial) throw new Error(`${avdName} is not running`);
        const opened = asked ? await startCapture(serial) : await captureOpened(serial, avdName);
        setWaiting(opened == null);
        if (opened == null) {
          setStatus(STEP_CAPTURE, "pending");
          return;
        }
        setPort(opened);
        setStatus(STEP_CAPTURE, "done");
        setStatus(STEP_DONE, "done");
        setDetail("");
      }
    } catch (e) {
      setStatus(step, "error");
      setError(String(e).replace(/^Error: /, ""));
    } finally {
      runningRef.current = false;
    }
  }

  async function retry() {
    setStatuses((prev) => {
      const next = [...prev];
      const failedIdx = next.findIndex((s) => s === "error");
      if (failedIdx >= 0) next[failedIdx] = "active";
      return next;
    });
    const failedIdx = statuses.findIndex((s) => s === "error");
    const step = failedIdx === STEP_CAPTURE ? STEP_CAPTURE : STEP_BOOT;
    runningRef.current = false;
    runFrom(step, step === STEP_CAPTURE);
  }

  const failed = statuses.some((s) => s === "error");
  const finished = statuses[STEP_DONE] === "done";

  return (
    <div className="rounded-md border border-line bg-surface p-5">
      <div className="flex items-start justify-between">
        <div>
          <p className="text-sm font-semibold text-txt">
            {waiting ? `${spaced(avdName)} is ready` : "Getting you to live traffic"}
          </p>
          <p className="mt-0.5 text-[12px] text-muted">
            {waiting
              ? "Your current capture keeps running. You can capture both at the same time."
              : finished
                ? "Beholder is inspecting this emulator."
                : `Setting up ${avdName} — you can watch the emulator window boot in parallel.`}
          </p>
        </div>
        <Button
          variant="ghost"
          size="icon"
          onClick={onCancel}
          title="Dismiss"
          aria-label="Dismiss"
        >
          <X size={14} />
        </Button>
      </div>

      <ol className={clsx("mt-4 flex flex-col gap-3", waiting && "hidden")}>
        {BOOT_STEP_LABELS.map((label, i) => {
          const st = statuses[i];
          if (i === STEP_CREATE && !createdNew) return null;
          return (
            <li key={label} className="flex items-start gap-3">
              <span className="mt-0.5 flex h-5 w-5 shrink-0 items-center justify-center">
                {st === "done" && (
                  <span className="flex h-5 w-5 items-center justify-center rounded-full bg-ok/15">
                    <Check size={12} className="text-ok" />
                  </span>
                )}
                {st === "active" && <Loader2 size={16} className="animate-spin text-accent" />}
                {st === "error" && <AlertCircle size={16} className="text-danger" />}
                {st === "pending" && <span className="h-2 w-2 rounded-full bg-muted/40" />}
              </span>
              <div className="min-w-0">
                <p
                  className={clsx(
                    "text-[13px] font-medium",
                    st === "pending" ? "text-muted/60" : "text-txt",
                    st === "active" && "text-accent",
                  )}
                >
                  {label}
                </p>
                {st === "active" && detail && (
                  <p className="mt-0.5 text-[11px] text-muted">
                    {detail}
                    {i === STEP_BOOT && elapsed > 2 ? ` · ${elapsed}s` : ""}
                  </p>
                )}
                {i === STEP_DONE && finished && (
                  <p className="mt-0.5 text-[11px] leading-relaxed text-muted">
                    Open your React Native app on the emulator — its network traffic appears here in
                    real time. Proxy :{port} · CA installed as system cert.
                  </p>
                )}
              </div>
            </li>
          );
        })}
      </ol>

      {waiting && (
        <Button
          variant="primary"
          className="mt-4"
          icon={Play}
          onClick={() => {
            choose();
            setWaiting(false);
            void runFrom(STEP_CAPTURE, true);
          }}
        >
          Capture this one too
        </Button>
      )}

      {failed && (
        <div className="mt-4 rounded-md border border-danger/40 bg-danger/10 p-3">
          <ErrorBox message={error ?? ""} className="border-0 bg-transparent p-0" />
          <div className="mt-2.5 flex items-center gap-3">
            <Button variant="primary" size="sm" icon={RotateCcw} onClick={retry}>
              Retry step
            </Button>
            <Button variant="ghost" size="sm" onClick={onCancel}>
              Dismiss
            </Button>
          </div>
        </div>
      )}

      {finished && (
        <Button
          variant="primary"
          className="mt-4"
          icon={ArrowRight}
          onClick={() => {
            choose();
            onCancel();
            setActiveView("requests");
          }}
        >
          View requests
        </Button>
      )}
    </div>
  );
}
