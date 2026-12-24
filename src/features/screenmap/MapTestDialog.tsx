import { useCallback, useEffect, useRef, useState } from "react";
import clsx from "clsx";
import { Check, CircleAlert, Eye, FlaskConical, FolderOpen, MousePointerClick, Undo2, X } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Checkbox } from "../../components/ui/Checkbox";
import { ErrorBox } from "../../components/ui/ErrorBox";
import { Input } from "../../components/ui/Input";
import { Modal } from "../../components/ui/Modal";
import { Select } from "../../components/ui/Select";
import { toast } from "../../components/ui/toast";
import { qError } from "../../lib/query";
import { pickFolder } from "../../lib/tauri";
import { useLab, useLabCommand } from "../../queries/lab";
import { useScreenshot } from "../../queries/screenmap";
import { useTraffic } from "../../store/traffic";
import { useLabSession } from "../lab/setupStore";
import { testName } from "../lab/summary";
import { plural } from "./summary";
import { addCheck, checkError, extendPath, nextScreens, suggestedName, testError, testIds, trimPath, type Checkpoint, type Draft, type MapTestStep } from "./testPath";
import type { Screen } from "./types";

interface NewTest {
  app: string;
  name: string;
  path: MapTestStep[];
}

function LandmarkPicker({ app, screen, value, onPick }: { app: string; screen: Screen; value: string; onPick: (id: string) => void }) {
  const shot = useScreenshot(app, screen.name, screen.lastSeen).data;
  const ids = testIds(screen);
  return (
    <div className="map-canvas flex min-h-0 flex-col items-center justify-center gap-3 overflow-auto border-x border-line p-3">
      {shot ? (
        <>
          <div className="relative max-w-full shrink-0 overflow-hidden rounded-[12px] shadow-[var(--shadow-3)]">
            <img src={shot} alt={`Screenshot of ${screen.name}`} className="block max-h-[min(43vh,345px)] w-auto max-w-full" />
            {ids.map(
              ({ id, bounds }) =>
                bounds && (
                  <button
                    key={id}
                    type="button"
                    title={id}
                    aria-label={`Check ${id}`}
                    aria-pressed={value === id}
                    onClick={() => onPick(id)}
                    className={clsx(
                      "focus-ring absolute rounded-[3px] border-2 transition-colors",
                      value === id ? "border-ok bg-ok/25 shadow-[0_0_0_1px_#1118]" : "border-accent bg-accent/10 hover:bg-accent/30",
                    )}
                    style={{
                      left: `${bounds[0] * 100}%`,
                      top: `${bounds[1] * 100}%`,
                      width: `${bounds[2] * 100}%`,
                      height: `${bounds[3] * 100}%`,
                    }}
                  />
                ),
            )}
          </div>
          {ids.some((e) => e.bounds) && <span className="text-center text-[11px] text-muted">Pick an outline to check it</span>}
        </>
      ) : (
        <div className="flex max-h-full w-full flex-col gap-2">
          <span className="text-center text-[11px] text-muted">
            {ids.length ? "Pick a testID to check" : screen.readOnlyIds?.length ? "Choose a read-only ID in the editor" : "No screenshot or testIDs recorded"}
          </span>
          {ids.map(({ id }) => (
            <button
              key={id}
              type="button"
              aria-pressed={value === id}
              onClick={() => onPick(id)}
              className={clsx(
                "press focus-ring flex items-center gap-2 rounded-lg border bg-surface p-2 text-left font-mono text-[11px]",
                value === id ? "border-ok text-ok" : "border-line hover:border-accent",
              )}
            >
              <span className="min-w-0 flex-1 break-all">{id}</span>
              {value === id && <Check size={13} className="shrink-0" />}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

export function MapTestDialog({ draft, onClose }: { draft: Draft; onClose: () => void }) {
  const lab = useLab();
  const setFolder = useLabCommand<{ dir: string }>("lab_set_dir");
  const create = useLabCommand<NewTest, string>("lab_create_map_test");
  const taken = lab.data?.tests.map((t) => testName(t.path)) ?? [];
  const [name, setName] = useState<string>();
  const [app, setApp] = useState(draft.map.app);
  const [path, setPath] = useState(draft.path);
  const [index, setIndex] = useState(() => {
    const missing = draft.path.findIndex((s) => checkError(s.check, s.requiresText, s.screen));
    return missing < 0 ? draft.path.length - 1 : missing;
  });
  const saving = create.isPending || setFolder.isPending;
  const close = useCallback(() => {
    if (!saving) onClose();
  }, [saving, onClose]);
  const title = name ?? suggestedName(path[path.length - 1].screen.name, taken);
  const { screen, check, recordedTap, requiresText } = path[index];
  const issue = checkError(check, requiresText, screen);
  const tapByText = check.tap !== null && typeof check.tap === "object";
  const last = path[path.length - 1];
  const routes = nextScreens(draft.map, last.screen.name);
  const list = useRef<HTMLOListElement>(null);
  useEffect(() => {
    list.current?.querySelector('[aria-current="step"]')?.scrollIntoView({ block: "nearest" });
  }, [index]);
  const ids = testIds(screen);
  const error = testError(title, app, taken);
  const missing = path.filter((s) => checkError(s.check, s.requiresText, s.screen)).length;
  const failure = qError(create.error ?? setFolder.error ?? lab.error);
  const canCreate = Boolean(lab.data) && !saving && !error && !missing;
  const update = (patch: Partial<Checkpoint>) => {
    if (saving) return;
    create.reset();
    setPath((previous) => previous.map((stop, i) => (i === index ? { ...stop, check: { ...stop.check, ...patch } } : stop)));
  };

  async function chooseFolder() {
    const dir = await pickFolder();
    if (dir) setFolder.mutate({ dir });
  }

  function save() {
    if (!canCreate) return;
    create.mutate(
      {
        name: title,
        app,
        path: path.map(({ check }) => ({ ...check, equals: check.equals || null })),
      },
      {
        onSuccess: (file) => {
          onClose();
          useLabSession.getState().selectTest(file);
          useTraffic.getState().setActiveView("lab");
          toast("Test created in Lab");
        },
      },
    );
  }

  return (
    <Modal open onClose={close} ariaLabel="Create test from map" width={820} className="max-w-full! overflow-hidden!">
      <header className="flex items-center gap-3 border-b border-line px-5 py-3">
        <FlaskConical size={19} className="text-accent" />
        <div className="min-w-0 flex-1">
          <h2 className="text-[15px] font-semibold">Create test from map</h2>
          <p className="text-[12px] text-muted">Review the suggested path. Argent waits for each check before continuing.</p>
        </div>
        <Button size="icon" icon={X} aria-label="Close test builder" disabled={saving} onClick={close} />
      </header>
      <div className="grid shrink-0 grid-cols-2 gap-4 border-b border-line px-5 py-3">
        <Input
          label="Test name, folders allowed"
          data-autofocus
          mono
          value={title}
          disabled={saving}
          onChange={(e) => {
            setName(e.target.value);
            create.reset();
          }}
        />
        <Input
          label="Launch app"
          mono
          value={app}
          disabled={saving}
          placeholder="com.example.shop"
          onChange={(e) => {
            setApp(e.target.value);
            create.reset();
          }}
        />
      </div>
      <div className="grid h-[min(400px,calc(85vh-196px))] min-h-0 grid-cols-[minmax(185px,1fr)_224px_minmax(260px,1.3fr)]">
        <section className="flex min-h-0 flex-col px-3 py-3" aria-label="Test path">
          <h3 className="mb-2 px-2 text-[12px] font-semibold">{plural(path.length, "step")}</h3>
          <ol ref={list} className="min-h-0 flex-1 overflow-y-auto px-1 py-1 motion-safe:scroll-smooth">
            {path.map(({ screen: s, check: c, requiresText: required }, i) => {
              const problem = checkError(c, required, s);
              const tap = typeof c.tap === "string" ? c.tap : c.tap?.text;
              const sameScreen = path[i + 1]?.screen.name === s.name;
              return (
                <li key={i} className="relative pb-1 last:pb-0">
                  {i < path.length - 1 && <span className="absolute bottom-0 left-[19px] top-7 w-px bg-line" />}
                  <button
                    type="button"
                    onClick={() => setIndex(i)}
                    aria-current={i === index ? "step" : undefined}
                    className={clsx(
                      "focus-ring relative flex w-full items-start gap-2 rounded-lg px-2 py-2.5 text-left transition-colors",
                      i === index ? "bg-accent/10" : "hover:bg-surface-2",
                    )}
                  >
                    <span
                      className={clsx(
                        "grid size-[23px] shrink-0 place-items-center rounded-full text-[11px] font-semibold",
                        i === index ? "bg-accent text-accent-fg" : "bg-surface-2 ring-1 ring-line",
                      )}
                    >
                      {i + 1}
                    </span>
                    <span className="min-w-0 flex-1">
                      <span className="block truncate text-[12px] font-semibold" title={s.name}>
                        {s.name}
                      </span>
                      <span className={clsx("mt-1 flex items-center gap-1 text-[11px]", problem ? "text-warn" : "text-muted")}>
                        {problem ? <CircleAlert size={12} className="shrink-0" /> : <Eye size={12} className="shrink-0" />}
                        <span className="truncate" title={problem ?? c.visible}>
                          {problem ?? c.visible}
                        </span>
                      </span>
                      {c.equals && (
                        <span className="mt-1 block truncate pl-4 text-[11px] text-ok" title={c.equals}>
                          “{c.equals}”
                        </span>
                      )}
                      {i < path.length - 1 && (
                        <span className="mt-1 flex items-center gap-1 text-[11px] text-muted">
                          <MousePointerClick size={12} className="shrink-0" />
                          <span className="truncate" title={tap}>
                            {c.tap === null ? (sameScreen ? "Next check" : "Automatic") : tap || "Tap missing"}
                          </span>
                        </span>
                      )}
                    </span>
                  </button>
                </li>
              );
            })}
          </ol>
          <div className="mt-2 flex items-center gap-2">
            <Select
              aria-label="Add step"
              value=""
              disabled={saving}
              onChange={(e) => {
                const action = e.target.value;
                if (!action) return;
                create.reset();
                if (action === "tap" || action === "check" || action === "recheck") {
                  setPath(addCheck(path, action));
                  setIndex(action === "tap" ? path.length - 1 : path.length);
                } else {
                  setPath(extendPath(draft.map, path, routes[Number(action)]));
                  setIndex(path.length);
                }
              }}
            >
              <option value="" disabled>+ Add step</option>
              <optgroup label="Same screen">
                <option value="tap">Tap, then check</option>
                <option value="recheck" disabled={!last.check.visible.trim() || last.screen.readOnlyIds?.includes(last.check.visible)}>Tap and check new text</option>
                <option value="check">Check another element</option>
              </optgroup>
              {routes.length > 0 && (
                <optgroup label="Recorded destinations">
                  {routes.map(({ screen: to, tap }, i) => (
                    <option key={i} value={i}>
                      {to.name} · {tap ?? "automatic"}
                    </option>
                  ))}
                </optgroup>
              )}
            </Select>
            {path.length > 1 && (
              <Button
                className="shrink-0"
                size="icon"
                icon={Undo2}
                aria-label="Remove last step"
                title="Remove last step"
                disabled={saving}
                onClick={() => {
                  create.reset();
                  setPath(trimPath(path));
                  setIndex(path.length - 2);
                }}
              />
            )}
          </div>
        </section>
        <LandmarkPicker key={screen.name} app={draft.map.app} screen={screen} value={check.visible} onPick={(visible) => update({ visible })} />
        <section key={index} className="anim-view-enter flex min-h-0 flex-col gap-3 overflow-auto px-5 py-4">
          <div>
            <h3 className="break-words text-[14px] font-semibold">{screen.name}</h3>
            <p className="mt-1 text-[12px] text-muted">Choose an element unique to this screen, or enter its testID.</p>
          </div>
          <datalist id="map-test-ids">
            {ids.map(({ id }) => (
              <option key={id} value={id} />
            ))}
          </datalist>
          <datalist id="map-check-ids">
            {ids.map(({ id }) => <option key={id} value={id} />)}
            {screen.readOnlyIds?.map((id) => <option key={id} value={id}>Read-only</option>)}
          </datalist>
          <Input
            label="Wait until visible"
            list="map-check-ids"
            mono
            placeholder="testID"
            value={check.visible}
            onChange={(e) => update({ visible: e.target.value })}
          />
          {!!screen.readOnlyIds?.length && (
            <div role="group" aria-label="Read-only IDs" className="flex max-h-24 shrink-0 flex-wrap items-center gap-1.5 overflow-auto p-0.5">
              <span className="text-[11px] text-muted">Read-only IDs</span>
              {screen.readOnlyIds.map((id) => (
                <Button key={id} size="sm" variant={check.visible === id ? "primary" : "subtle"} disabled={saving}
                  aria-label={`Check ${id}`} aria-pressed={check.visible === id} onClick={() => update({ visible: id })} className="max-w-full">
                  <code className="truncate" title={id}>{id}</code>
                </Button>
              ))}
            </div>
          )}
          <Input
            label={requiresText ? "Expected text after tap" : "Expected text (optional)"}
            required={requiresText}
            placeholder="Exact text on this element"
            value={check.equals}
            onChange={(e) => update({ equals: e.target.value })}
          />
          {index < path.length - 1 && (
            <div className="flex flex-col gap-2 border-t border-line pt-3">
              <Checkbox
                label="Tap to continue"
                checked={check.tap !== null}
                onChange={(e) => update({ tap: e.target.checked ? (ids.find((v) => v.id === recordedTap)?.id ?? "") : null })}
              />
              {check.tap !== null ? (
                <div className="grid grid-cols-[86px_minmax(0,1fr)] gap-2">
                  <Select
                    aria-label="Tap by"
                    value={tapByText ? "text" : "id"}
                    onChange={(e) => update({ tap: e.target.value === "text" ? { text: "" } : "" })}
                  >
                    <option value="id">testID</option>
                    <option value="text">Text</option>
                  </Select>
                  <Input
                    aria-label={tapByText ? "Text to tap" : "Element to tap"}
                    list={tapByText ? undefined : "map-test-ids"}
                    mono={!tapByText}
                    placeholder={tapByText ? "Text to tap" : "testID to tap"}
                    value={typeof check.tap === "string" ? check.tap : check.tap.text}
                    onChange={(e) => update({ tap: tapByText ? { text: e.target.value } : e.target.value })}
                  />
                </div>
              ) : (
                <span className="text-[11px] text-muted">
                  {screen.name === path[index + 1].screen.name ? "Check the next element without a tap." : "Wait for the next screen to appear automatically."}
                </span>
              )}
            </div>
          )}
          {issue && (
            <span className="text-[12px] text-warn" role="status">
              {issue}
            </span>
          )}
        </section>
      </div>
      {(error || failure) && <ErrorBox compact message={error ?? failure ?? ""} className="mx-4 mb-2" />}
      <footer className="flex shrink-0 items-center gap-2 border-t border-line px-5 py-3">
        <div className="min-w-0 flex-1 text-[11px] text-muted" role="status">
          {lab.data ? (
            <>
              <p className="truncate font-mono" title={lab.data.dir}>
                .argent/e2e/{title}.yaml
              </p>
              {missing ? (
                <p className="text-warn">Review {plural(missing, "step")} before saving.</p>
              ) : (
                <p>Opens in Lab for review before you run it.</p>
              )}
            </>
          ) : lab.isPending ? (
            "Loading Lab…"
          ) : (
            "Choose where Lab saves your tests."
          )}
        </div>
        <Button disabled={saving} onClick={close}>
          Cancel
        </Button>
        {lab.data ? (
          <Button variant="primary" icon={FlaskConical} disabled={!canCreate} onClick={save}>
            {create.isPending ? "Creating…" : "Create in Lab"}
          </Button>
        ) : (
          <Button variant="primary" icon={FolderOpen} disabled={lab.isPending || saving} onClick={() => void chooseFolder()}>
            Choose Lab folder
          </Button>
        )}
      </footer>
    </Modal>
  );
}
