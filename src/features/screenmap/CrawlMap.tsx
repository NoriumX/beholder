import { useMemo, useState } from "react";
import clsx from "clsx";
import { ArrowLeft, ArrowRight, CornerDownLeft, ImageOff, Maximize2, Moon, MousePointerClick, Scan, Smartphone, TriangleAlert, Type, Waypoints, X } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Modal } from "../../components/ui/Modal";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { CanvasBoard, type BoardItem, type BoardLink } from "../canvas/CanvasBoard";
import { evidenceGroups, imageReferences, type Crawl, type CrawlScreen } from "./crawl";
import { ElementMap } from "./ElementMap";
import { layoutScreenMap } from "./layout";
import { plural } from "./summary";

const tabs = [{ value: "findings", label: "Findings" }, { value: "actions", label: "Actions" }] as const;
const conditions = new Map([["dark", "Dark mode"], ["fontscale", "Font scaling"], ["rotate", "Rotation"], ["rtl", "Right to left"],
  ["permission-deny", "Permissions denied"], ["process-death", "Process restart"], ["recreate", "Activity recreation"]]);
const rules = new Map([["a11y-target-size", "Small touch target"], ["text-cut-off", "Possible text clipping"], ["state-lost", "State lost"]]);
const readable = (s: string) => s.replace(/-/g, " ").replace(/^./, (c) => c.toUpperCase());
const title = (s: string) => conditions.get(s) ?? readable(s);
const card = "focus-ring group flex h-full w-full cursor-[inherit] flex-col overflow-hidden rounded-2xl border border-line bg-surface text-left shadow-[var(--shadow-2)] hover:border-accent";
type Group = CrawlScreen["findings"];

function Evidence({ group, image, selected, select, expand }: {
  group: Group; image?: string; selected: boolean; select: () => void; expand: () => void;
}) {
  const { condition, detail } = group[0];
  const Icon = condition === "dark" ? Moon : condition === "fontscale" ? Type : Scan;
  const bounds = detail.match(/^\[(\d+),(\d+),(\d+),(\d+)\]/)?.slice(1).map(Number);
  const [size, setSize] = useState({ width: 0, height: 0 });
  const region = bounds && bounds[2] <= size.width && bounds[3] <= size.height ? bounds : null;
  return (
    <button type="button" aria-pressed={selected} aria-label={title(condition)} onClick={select} onDoubleClick={expand}
      className={clsx(card, selected && "ring-2 ring-accent")}>
      <span className="flex h-11 w-full shrink-0 items-center gap-2 px-3.5 text-[14px] font-semibold">
        <Icon size={16} className="text-muted" />{title(condition)}
        <span className="ml-auto rounded-md bg-warn/10 px-2 py-1 text-[11px] font-medium text-warn">{plural(group.length, "finding")}</span>
      </span>
      <span className="relative block min-h-0 w-full flex-1 overflow-hidden border-y border-line bg-surface-2">
        {image ? <span className="absolute inset-x-0 block" style={region ? {
          top: "50%", transform: `translateY(-${(region[1] + region[3]) * 50 / size.height}%)`,
        } : { top: 0 }}>
          <img src={image} draggable={false} className="block h-auto w-full" alt={`${title(condition)} capture detail`}
            onLoad={({ currentTarget: el }) => setSize({ width: el.naturalWidth, height: el.naturalHeight })} />
          {region && <span className="absolute rounded border-2 border-amber-600 bg-amber-400/15" style={{
            left: `${region[0] * 100 / size.width}%`, width: `${(region[2] - region[0]) * 100 / size.width}%`,
            top: `${region[1] * 100 / size.height}%`, height: `${(region[3] - region[1]) * 100 / size.height}%`,
          }} />}
        </span> : <span className="flex h-full items-center justify-center gap-2 text-muted"><ImageOff size={16} />No capture</span>}
      </span>
      <span className="flex h-10 w-full shrink-0 items-center gap-2 px-3.5 text-[12px]">
        <TriangleAlert size={14} className="shrink-0 text-warn" />
        <span className="truncate">{[...new Set(group.map((f) => rules.get(f.rule) ?? readable(f.rule)))].join(" · ")}</span>
        {image && <Maximize2 className="ml-auto shrink-0 text-muted" size={13} />}
      </span>
    </button>
  );
}

function BaseScreen({ info, image, selected, select, expand }: {
  info: CrawlScreen; image?: string; selected: boolean; select: () => void; expand: () => void;
}) {
  const loops = info.actions.filter((a) => a.to === info.screen.name).length;
  return (
    <button type="button" aria-pressed={selected} aria-label={`Inspect ${info.title}`} className={clsx(card, selected && "ring-2 ring-accent")}
      onClick={select} onDoubleClick={expand}>
      <span className="flex h-12 w-full shrink-0 items-center gap-2 px-3 text-[14px] font-semibold">
        <Smartphone size={16} className="shrink-0 text-accent"/><span className="truncate">{info.title}</span>
        {info.findings.length > 0 && <span className="ml-auto flex items-center gap-1 rounded-md bg-warn/10 px-1.5 py-0.5 text-[12px] text-warn">
          <TriangleAlert size={13}/>{info.findings.length}</span>}
      </span>
      <span className="flex min-h-0 w-full flex-1 overflow-hidden border-y border-line bg-bg">
        {image ? <img draggable={false} src={image} alt={info.title} className="h-full w-full object-contain" /> : <ElementMap screen={info.screen} />}
      </span>
      <span className="flex h-10 w-full items-center gap-1 px-3 text-[11px] text-muted">
        <MousePointerClick size={14}/>
        {plural(info.actions.length, "action")}{loops > 0 && <span className="ml-auto flex items-center gap-1"><CornerDownLeft size={14}/>{loops === info.actions.length ? "Same screen" : plural(loops, "return")}</span>}
      </span>
    </button>
  );
}

export function CrawlMap({ crawl, onBack }: { crawl: Crawl; onBack?: () => void }) {
  const { map, details, images } = crawl;
  const layout = useMemo(() => layoutScreenMap(map), [map]);
  const references = useMemo(() => [...imageReferences(crawl)], [crawl]);
  const available = references.filter((name) => images.has(name)).length;
  const partial = crawl.warnings.length > 0 || crawl.checks == null || available < references.length;
  const [id, setId] = useState(map.screens[0].name);
  const [groupIndex, setGroupIndex] = useState<number | null>(null);
  const [tab, setTab] = useState<"actions" | "findings">(details.get(id)?.findings.length ? "findings" : "actions");
  const [capture, setCapture] = useState(0);
  const [preview, setPreview] = useState<string>();
  const info = details.get(id)!;
  const groups = evidenceGroups(info);
  const chosen = groupIndex == null ? null : groups[groupIndex];
  const source = info.captures[capture]?.[1];
  const selected = chosen ? `finding:${id}:${groupIndex}` : `screen:${id}`;
  const currentImage = images.get(chosen ? chosen[0].after : source);
  const all = [...details.values()];
  const total = all.reduce((n, s) => n + s.findings.length, 0);
  const actions = all.reduce((n, s) => n + s.actions.length, 0);
  function selectScreen(key: string) {
    if (id !== key) setCapture(0);
    setId(key);
    setGroupIndex(null);
    setTab(details.get(key)?.findings.length ? "findings" : "actions");
  }
  function selectGroup(index: number) {
    setGroupIndex(index);
    setTab("findings");
  }
  const links: BoardLink[] = map.transitions.filter((t) => t.from !== t.to).map(({ from, to }) => ({ from: `screen:${from}`, to: `screen:${to}` }));
  const items: BoardItem[] = [];
  const spacing = total ? 2.7 : 1.4;
  const rowSpacing = Math.max(1.7, groups.length * 0.78);
  for (const { screen, x, y } of layout.nodes) {
    const entry = details.get(screen.name)!;
    const image = images.get(entry.captures[id === screen.name ? capture : 0]?.[1]);
    const key = `screen:${screen.name}`;
    const left = x * spacing, top = y * rowSpacing;
    items.push({
      id: key, x: left, y: top, width: 218, height: 562,
      content: <BaseScreen info={entry} image={image} selected={key === selected} select={() => selectScreen(screen.name)} expand={() => setPreview(image)} />,
    });
    if (screen.name !== id) continue;
    groups.forEach((group, index) => {
      const tag = `finding:${id}:${index}`;
      const after = images.get(group[0].after);
      links.push({ from: key, to: tag, evidence: true });
      items.push({
        id: tag, x: left + 366, y: top + (groups.length === 1 ? 158 : 6) + 300 * index, width: 320, height: 250,
        content: <Evidence group={group} selected={tag === selected} image={after}
          select={() => selectGroup(index)} expand={() => setPreview(after)} />,
      });
    });
  }
  return (
    <div className="panel flex h-full min-h-0 flex-col overflow-hidden text-[12px] text-txt">
      <header className="flex h-14 shrink-0 items-center gap-3 border-b border-line px-3">
        {onBack && <Button size="icon" icon={ArrowLeft} aria-label="Back to apps" title="Back to apps" onClick={onBack} />}
        <h1 className="flex shrink-0 items-center gap-2 text-[14px] font-semibold"><Waypoints className="text-accent" size={18} />Screen map</h1>
        <span className="text-muted">/</span>
        <strong className="truncate text-[13px]">{map.app}</strong>
        <span className="shrink-0 rounded-md bg-surface-2 px-2 py-1 text-[11px] text-muted">apksim import</span>
        {partial && <span className="shrink-0 text-warn">Partial evidence</span>}
        <span className="ml-auto truncate text-muted">{plural(map.screens.length, "screen")} · {plural(actions, "action")}</span>
        <span className="flex shrink-0 items-center gap-1.5 font-medium text-warn"><TriangleAlert size={15} />{plural(total, "finding")}</span>
      </header>
      <div className="flex min-h-0 flex-1">
        <CanvasBoard items={items} links={links} selected={selected} />
        <aside aria-label="Crawl inspector" className="flex w-[clamp(278px,25vw,352px)] shrink-0 flex-col overflow-y-auto border-l border-line bg-surface">
          <section className="space-y-3 border-b border-line p-4">
            <div className="flex items-center justify-between gap-1">
              <h2 className="font-semibold text-muted">Inspector</h2>
              <Button size="sm" icon={Maximize2} disabled={!currentImage} onClick={() => setPreview(currentImage)}>Full capture</Button>
            </div>
            <div>
              <h3 className="break-words text-[18px] font-semibold">{info.title}</h3>
              <p className="mt-1 break-all font-mono text-[11px] text-muted">{info.activity || id}</p>
            </div>
            {map.screens.length > 1 && <select className="focus-ring w-full rounded-md border border-line bg-bg p-1.5" aria-label="Select screen" value={id} onChange={(e) => selectScreen(e.target.value)}>
              {all.map((s) => <option key={s.screen.name} value={s.screen.name}>{s.title} · {s.screen.name}</option>)}
            </select>}
            {info.captures.length > 1 && <select aria-label="Capture variant" value={capture} className="w-full rounded-md border border-line bg-bg p-1.5"
              onChange={(e) => { setCapture(Number(e.target.value)); setGroupIndex(null); }}>
              {info.captures.map(([name], i) => <option key={name} value={i}>{name}</option>)}
            </select>}
            {!currentImage && <p className="text-warn">Capture unavailable. Include the screens and sweep folders with crawl.json.</p>}
          </section>
          <div className="px-4 pt-4">
            <SegmentedControl options={tabs.map((t) => ({ ...t, label: `${t.label}  ${info[t.value].length}` }))}
              value={tab} onChange={setTab} ariaLabel="Inspect screen" className="w-full [&_button]:flex-1 [&_[aria-checked=true]]:text-txt [&_[aria-checked=true]]:bg-accent/15" />
          </div>
          {tab === "findings" ? <div className="p-4">
            {!groups.length && <p className="text-muted">No findings reported on this screen.</p>}
            {groups.map((group, i) => <section key={i} className="mb-5 last:mb-0">
              <h3 className="mb-1.5 flex items-center gap-2 font-semibold text-muted">
                {title(group[0].condition)}
                <span className="h-px flex-1 bg-line" />
              </h3>
              {group.map((f, j) => <button key={j} type="button" onClick={() => selectGroup(i)}
                className={clsx("focus-ring -mx-2 flex w-[calc(100%+16px)] gap-2 rounded-lg px-2 py-2 text-left hover:bg-surface-2", groupIndex === i && "bg-accent/10")}>
                <TriangleAlert size={15} className="mt-0.5 shrink-0 text-warn"/>
                <span className="min-w-0 space-y-1">
                  <strong className="block break-words font-medium">{rules.get(f.rule) ?? readable(f.rule)}{f.allowed && " · Allowed"}</strong>
                  <span className="block break-words leading-relaxed text-txt/75">{f.detail.replace(/^\[[\d, ]+\] /, "")}</span>
                </span>
              </button>)}
            </section>)}
          </div> : <div className="p-4">
            {info.steps.length > 0 && <div className="mb-3"><h3 className="font-semibold">Path to screen</h3>
              {info.steps.map((s, i) => <div key={i} className="break-all font-mono text-muted">{s}</div>)}</div>}
            {info.actions.length === 0 && <span className="text-muted">No recorded actions.</span>}
            {info.actions.map((a, i) => <button key={i} type="button" disabled={!details.has(a.to)} onClick={() => selectScreen(a.to)}
              className="focus-ring flex w-full items-center gap-2 border-b border-line py-2 text-left hover:text-accent">
              <span className="min-w-0 flex-1 break-words">{a.label}</span>
              {a.to === id ? <CornerDownLeft size={14} aria-label="Same screen" /> : <ArrowRight size={14}/>}
              <span className="max-w-[45%] truncate text-muted">{a.to === id ? "Same screen" : details.get(a.to)?.title ?? "Unresolved"}</span>
            </button>)}
          </div>}
          {chosen && tab === "findings" && chosen[0].reproduce.length > 0 && <section className="mx-4 mb-4 rounded-lg border border-line bg-bg p-3">
            <h3 className="mb-2 font-medium text-muted">Reproduction steps</h3>
            {chosen[0].reproduce.map((line, i) => <div key={i} className="break-all font-mono text-[11px] leading-5">{line}</div>)}
          </section>}
          <section className="mt-auto space-y-2 border-t border-line p-4 text-muted">
            <h3 className="font-semibold text-txt">Crawl summary</h3>
            {crawl.conditions.length > 0 && <details>
              <summary className="focus-ring cursor-pointer">Planned conditions ({crawl.conditions.length})</summary>
              <p className="mt-1 break-words">{crawl.conditions.join(", ")}</p>
            </details>}
            <div className="flex justify-between">Checks run<span className="text-txt">{crawl.checks ?? "Unknown"}</span></div>
            <div className="flex justify-between">Image evidence<span className={available < references.length ? "text-warn" : "text-txt"}>
              {references.length ? `${available} of ${references.length} images` : "None referenced"}
            </span></div>
            {crawl.seconds != null && <div className="flex justify-between">Duration<span className="text-txt">{crawl.seconds} s</span></div>}
            {crawl.warnings.map((warning, i) => <p className="break-words text-warn" key={i}>{warning}</p>)}
            <p className="pt-1 text-[11px]">Read-only · Available for this session</p>
          </section>
        </aside>
      </div>
      {preview && <Modal open onClose={() => setPreview(undefined)} ariaLabel="Full capture" width={560}>
        <Button size="icon" icon={X} aria-label="Close capture" className="absolute right-2 top-2 bg-surface" onClick={() => setPreview(undefined)} />
        <img src={preview} alt="Full capture" className="max-h-[84vh] object-contain" />
      </Modal>}
    </div>
  );
}
