import { useCallback, useEffect, useRef, useState } from "react";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Input";
import { invoke } from "../../lib/tauri";
import { qError } from "../../lib/query";
import { tapFrame, type Tile } from "./canvas";

interface Preview { label: string; token: string }

function cancel(token: string) {
  void invoke("canvas_cancel_tap", { token }).catch(() => {});
}

export function ManualTap({ tile, now }: { tile: Tile; now: number }) {
  const [app, setApp] = useState("");
  const [target, setTarget] = useState("");
  const [preview, setPreview] = useState<Preview | null>(null);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const pending = useRef<Preview | null>(null);
  const generation = useRef(0);
  const fresh = tapFrame(tile, now) !== null;
  const clear = useCallback(() => {
    generation.current++;
    if (pending.current) cancel(pending.current.token);
    pending.current = null;
    setPreview(null);
    setBusy(false);
    setMessage("");
  }, []);

  useEffect(() => {
    window.addEventListener("blur", clear);
    return () => {
      window.removeEventListener("blur", clear);
      clear();
    };
  }, [clear]);
  useEffect(() => {
    if (!fresh) clear();
  }, [fresh, clear]);
  useEffect(() => {
    if (!preview) return;
    const timer = window.setTimeout(clear, 10000);
    return () => window.clearTimeout(timer);
  }, [preview, clear]);

  async function act() {
    const frame = tapFrame(tile, Date.now());
    if (frame === null || busy) return;
    const current = ++generation.current;
    const device = { serial: tile.serial, transport: tile.transport, since: tile.since, app: app.trim(), target: target.trim() };
    setBusy(true);
    setMessage("");
    try {
      if (preview) {
        await invoke("canvas_confirm_tap", { device, frame, token: preview.token });
        if (generation.current === current) setMessage("Argent confirmed one tap. Check the screen for its effect.");
      } else {
        const next = await invoke<Preview>("canvas_preview_tap", { device, frame });
        if (generation.current !== current) return cancel(next.token);
        pending.current = next;
        setPreview(next);
      }
    } catch (error) {
      if (generation.current === current) setMessage(qError(error) ?? "Could not verify this tap.");
    } finally {
      if (generation.current === current) {
        if (preview) {
          cancel(preview.token);
          pending.current = null;
          setPreview(null);
        }
        setBusy(false);
      }
    }
  }

  return (
    <details className="border-b border-line p-4" onToggle={(e) => { if (!e.currentTarget.open) clear(); }}>
      <summary className="cursor-pointer font-semibold">Manual tap</summary>
      <div className="mt-3 space-y-3">
        <p className="text-muted">Preview a labeled control on a dedicated test app. Only the confirmation sends input.</p>
        <Input label="Foreground package" value={app} disabled={busy || !!preview} onChange={(e) => { setApp(e.target.value); setMessage(""); }} />
        <Input label="Target ID" value={target} disabled={busy || !!preview} onChange={(e) => { setTarget(e.target.value); setMessage(""); }} />
        {preview && <p className="break-words text-warn">Tap “{preview.label}” once on {tile.serial}? This can change app data.</p>}
        {!fresh && <p className="text-muted">Wait for an idle device and a fresh screen.</p>}
        <div className="flex flex-wrap gap-2">
          <Button size="sm" variant={preview ? "primary" : "subtle"} disabled={busy || !fresh || !target.trim() || !app.trim()}
            onClick={() => void act()}>{busy ? "Checking…" : preview ? "Send one tap" : "Preview target"}</Button>
          {(preview || busy) && <Button size="sm" onClick={clear}>Cancel</Button>}
        </div>
        {message && <p className="whitespace-pre-wrap break-words" role="status">{message}</p>}
      </div>
    </details>
  );
}
