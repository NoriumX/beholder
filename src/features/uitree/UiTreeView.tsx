import { useEffect, useMemo, useRef, useState } from "react";
import clsx from "clsx";
import { ChevronDown, ChevronRight, Copy, Image, List, MousePointerClick, RefreshCw, Search, Square, TextCursorInput, ToggleLeft, Type } from "lucide-react";
import { Toggle } from "../../components/ui/Toggle";
import { Button } from "../../components/ui/Button";
import { ErrorBox } from "../../components/ui/ErrorBox";
import { Input } from "../../components/ui/Input";
import { EmptyState } from "../../components/ui/primitives";
import { toast } from "../../components/ui/toast";
import { qError } from "../../lib/query";
import { useUiTree } from "../../queries/uitree";
import { useTraffic } from "../../store/traffic";
import {
  ancestorIds,
  compactTree,
  countNodes,
  defaultExpanded,
  filterTree,
  findNode,
  formatBounds,
  nodeAt,
  nodeKind,
  rowLabel,
  shortClass,
  shortId,
  visibleRows,
  unnamedControls,
  withIds,
} from "./tree";
import type { NodeKind } from "./tree";
import type { TreeNode, UiScreen } from "./types";

const KIND_ICON: Record<NodeKind, React.ComponentType<{ size?: number; className?: string }>> = {
  text: Type,
  button: MousePointerClick,
  input: TextCursorInput,
  image: Image,
  list: List,
  toggle: ToggleLeft,
  view: Square,
};

function copyText(value: string, message: string) {
  navigator.clipboard.writeText(value).then(
    () => toast(message),
    () => toast("Could not copy to the clipboard", "danger"),
  );
}

function Row({
  node,
  depth,
  open,
  selected,
  hovered,
  onToggle,
  onSelect,
  onHover,
}: {
  node: TreeNode;
  depth: number;
  open: boolean;
  selected: boolean;
  hovered: boolean;
  onToggle: () => void;
  onSelect: () => void;
  onHover: (id: string | null) => void;
}) {
  const branch = node.children.length > 0;
  const kind = nodeKind(node);
  const Icon = KIND_ICON[kind];
  const title = node.text || node.contentDesc;
  const id = shortId(node.resourceId);
  return (
    <div
      data-node={node.id}
      role="treeitem"
      aria-selected={selected}
      aria-expanded={branch ? open : undefined}
      onMouseEnter={() => onHover(node.id)}
      onMouseLeave={() => onHover(null)}
      className={clsx(
        "flex h-7 items-stretch rounded-[6px] pr-2 text-[12px]",
        selected ? "bg-accent/[0.12] shadow-[inset_2px_0_0_var(--accent)]" : hovered ? "bg-surface-2" : "hover:bg-surface-2/60",
      )}
    >
      {Array.from({ length: depth }, (_, i) => (
        <span key={i} className="w-3 shrink-0 border-l border-line/70 first:ml-[11px]" aria-hidden="true" />
      ))}
      <button
        type="button"
        onClick={onToggle}
        disabled={!branch}
        tabIndex={-1}
        aria-label={open ? "Collapse" : "Expand"}
        className={clsx("flex w-5 shrink-0 items-center justify-center text-muted hover:text-txt", !branch && "invisible")}
      >
        {open ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
      </button>
      <button type="button" onClick={onSelect} className="flex min-w-0 flex-1 items-center gap-2 text-left">
        <Icon size={13} className={clsx("shrink-0", kind === "button" || kind === "input" ? "text-accent" : "text-muted")} />
        {title ? (
          <span className="min-w-0 truncate text-txt">{title}</span>
        ) : id ? (
          <span className="min-w-0 truncate font-mono text-[11px] text-txt/85">{id}</span>
        ) : (
          <span className="min-w-0 truncate text-muted">{shortClass(node.class)}</span>
        )}
        {title && id && <span className="min-w-0 shrink-[2] truncate font-mono text-[11px] text-muted">{id}</span>}
        <span className="flex-1" />
        {(title || id) && <span className="shrink-0 text-[11px] text-muted/80">{shortClass(node.class)}</span>}
        {!node.enabled && <span className="shrink-0 text-[11px] text-danger">disabled</span>}
        {node.checked && <span className="shrink-0 text-[11px] text-accent">checked</span>}
        {branch && !open && <span className="shrink-0 rounded-full bg-surface-2 px-1.5 text-[10px] text-muted ring-1 ring-line">{countNodes(node.children)}</span>}
      </button>
    </div>
  );
}

function Attribute({ name, value, onCopy }: { name: string; value: string; onCopy?: () => void }) {
  return (
    <div className="flex items-start gap-3 border-b border-line px-3.5 py-2 text-[12px] last:border-b-0">
      <span className="w-[96px] shrink-0 text-muted">{name}</span>
      <span className="min-w-0 flex-1 break-all font-mono text-txt">{value || <span className="text-muted">empty</span>}</span>
      {onCopy && value && (
        <Button variant="ghost" size="icon" aria-label={`Copy ${name}`} title={`Copy ${name}`} onClick={onCopy}>
          <Copy size={13} />
        </Button>
      )}
    </div>
  );
}

function Box({ node, screen, tone }: { node: TreeNode; screen: UiScreen; tone: "selected" | "hover" }) {
  const [left, top, right, bottom] = node.bounds;
  return (
    <div
      aria-hidden="true"
      className={clsx(
        "pointer-events-none absolute",
        tone === "selected"
          ? "bg-accent/20 shadow-[0_0_0_2px_var(--accent),0_0_0_9999px_rgba(0,0,0,0.35)]"
          : "shadow-[0_0_0_1px_var(--accent)]",
      )}
      style={{
        left: `${(left / screen.width) * 100}%`,
        top: `${(top / screen.height) * 100}%`,
        width: `${((right - left) / screen.width) * 100}%`,
        height: `${((bottom - top) / screen.height) * 100}%`,
      }}
    />
  );
}

function ScreenPreview({
  screen,
  roots,
  selected,
  hovered,
  onPick,
  onHover,
}: {
  screen: UiScreen;
  roots: TreeNode[];
  selected: TreeNode | null;
  hovered: TreeNode | null;
  onPick: (node: TreeNode) => void;
  onHover: (id: string | null) => void;
}) {
  const point = (e: React.MouseEvent<HTMLDivElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    return nodeAt(roots, ((e.clientX - rect.left) / rect.width) * screen.width, ((e.clientY - rect.top) / rect.height) * screen.height);
  };
  return (
    <div className="flex h-full min-h-0 flex-col items-center gap-2">
      <div
        className="relative max-h-full cursor-crosshair overflow-hidden rounded-[14px] ring-1 ring-line"
        style={{ aspectRatio: `${screen.width} / ${screen.height}`, height: "100%" }}
        onMouseMove={(e) => onHover(point(e)?.id ?? null)}
        onMouseLeave={() => onHover(null)}
        onClick={(e) => {
          const node = point(e);
          if (node) onPick(node);
        }}
      >
        <img src={screen.src} alt="The device screen when the tree was read" className="block h-full w-full select-none" draggable={false} />
        {hovered && hovered.id !== selected?.id && <Box node={hovered} screen={screen} tone="hover" />}
        {selected && <Box node={selected} screen={screen} tone="selected" />}
      </div>
      <p className="shrink-0 text-[11px] text-muted">
        {hovered ? `${shortClass(hovered.class)} ${rowLabel(hovered)}`.trim() : "Click the screen to find an element in the tree"}
      </p>
    </div>
  );
}

function Details({ node }: { node: TreeNode }) {
  const flag = (value: boolean) => String(value);
  return (
    <section className="rounded-[10px] bg-surface ring-1 ring-line">
      <header className="flex items-center gap-2 border-b border-line px-3.5 py-2.5 text-[13px] font-semibold">
        {shortClass(node.class)}
        <span className="flex-1" />
        <Button
          variant="subtle"
          size="sm"
          icon={TextCursorInput}
          disabled={!node.resourceId}
          onClick={() => copyText(node.resourceId, "Resource id copied to clipboard")}
        >
          Copy resource-id
        </Button>
      </header>
      <Attribute name="class" value={node.class} />
      <Attribute
        name="resource-id"
        value={node.resourceId}
        onCopy={() => copyText(node.resourceId, "Resource id copied to clipboard")}
      />
      <Attribute name="id (short)" value={shortId(node.resourceId)} />
      <Attribute name="text" value={node.text} onCopy={() => copyText(node.text, "Text copied to clipboard")} />
      <Attribute
        name="content-desc"
        value={node.contentDesc}
        onCopy={() => copyText(node.contentDesc, "Content description copied to clipboard")}
      />
      <Attribute name="package" value={node.package} />
      <Attribute name="bounds" value={formatBounds(node.bounds)} />
      <Attribute name="clickable" value={flag(node.clickable)} />
      <Attribute name="enabled" value={flag(node.enabled)} />
      <Attribute name="focused" value={flag(node.focused)} />
      <Attribute name="checked" value={flag(node.checked)} />
      <Attribute name="scrollable" value={flag(node.scrollable)} />
      <Attribute name="children" value={String(node.children.length)} />
    </section>
  );
}

export function UiTreeView() {
  const serial = useTraffic((s) => s.targetSerial);
  const query = useUiTree(serial, useTraffic((s) => s.targetAvd));
  const [filter, setFilter] = useState("");
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  const [selected, setSelected] = useState<string | null>(null);
  const [hover, setHover] = useState<string | null>(null);
  const [layout, setLayout] = useState(false);
  const treeRef = useRef<HTMLDivElement>(null);

  const roots = useMemo(() => withIds(query.data?.roots ?? []), [query.data]);
  const unnamed = useMemo(() => unnamedControls(roots), [roots]);
  const screen = query.data?.screen ?? null;
  const filtering = filter.trim().length > 0;
  const base = useMemo(() => (layout ? roots : compactTree(roots)), [roots, layout]);
  const shown = useMemo(() => filterTree(base, filter), [base, filter]);
  const listed = useMemo(() => {
    const ids = new Set<string>();
    const walk = (list: TreeNode[]) => list.forEach((n) => (ids.add(n.id), walk(n.children)));
    walk(base);
    return ids;
  }, [base]);
  const visible = (id: string) => [id, ...ancestorIds(id).reverse()].find((candidate) => listed.has(candidate)) ?? null;
  const rows = useMemo(() => visibleRows(shown, expanded, filtering), [shown, expanded, filtering]);
  const current = findNode(roots, selected);
  const hovered = findNode(roots, hover);
  const hoveredRow = hover ? visible(hover) : null;

  function pick(node: TreeNode) {
    const id = visible(node.id) ?? node.id;
    setFilter("");
    setExpanded((prev) => new Set([...prev, ...ancestorIds(id)]));
    setSelected(id);
    requestAnimationFrame(() => treeRef.current?.querySelector(`[data-node="${id}"]`)?.scrollIntoView({ block: "nearest" }));
  }

  useEffect(() => {
    setExpanded(defaultExpanded(base, layout ? 3 : Infinity));
  }, [base, layout]);

  useEffect(() => {
    setSelected(null);
  }, [roots]);

  function refresh() {
    if (serial) query.refetch();
  }

  function toggle(id: string) {
    setExpanded((prev) => {
      const next = new Set(prev);
      if (!next.delete(id)) next.add(id);
      return next;
    });
  }

  if (!serial) {
    return (
      <div className="panel h-full">
        <EmptyState icon={<Search size={18} />} title="Open a device to read its UI tree" hint="Choose its tab above, or start one with +." />
      </div>
    );
  }

  const error = query.error ? (qError(query.error) ?? "Could not read the UI tree") : null;

  return (
    <div className="panel flex h-full min-h-0 flex-col">
      <div className="flex shrink-0 items-center gap-2 border-b border-line px-4 py-2.5">
        <Button variant="primary" size="sm" icon={RefreshCw} onClick={refresh} disabled={query.isFetching}>
          {query.isFetching ? "Reading..." : "Refresh"}
        </Button>
        <div className="w-[280px]">
          <Input
            mono
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
            placeholder="Filter by class, id, text, description"
            aria-label="Filter nodes"
            trailingIcon={Search}
          />
        </div>
        {roots.length > 0 && (
          <>
            <Button size="sm" variant="subtle" disabled={!unnamed.length}
              title="Find the next enabled clickable control without text or an accessible description"
              onClick={() => pick(unnamed[(unnamed.findIndex((n) => n.id === selected) + 1) % unnamed.length])}>
              Unnamed controls · {unnamed.length}
            </Button>
            <label className="ml-auto flex items-center gap-2 text-[12px] text-muted" title="Also list the containers that have no text, id or action">
              Show layout
              <Toggle checked={layout} onChange={setLayout} label="Show layout containers" />
            </label>
            <span className="font-mono text-[11px] text-muted">
              {filtering ? `${countNodes(shown)} of ${countNodes(base)}` : countNodes(base)}
              {layout ? "" : ` of ${countNodes(roots)}`} nodes
            </span>
          </>
        )}
      </div>

      {error && <ErrorBox className="m-4" message={error} />}

      {roots.length === 0 && !error ? (
        <EmptyState
          icon={<Search size={18} />}
          title={query.isFetching ? "Reading the screen" : "No UI tree yet"}
          hint="Refresh to capture the hierarchy of the app in the foreground."
        />
      ) : (
        <div className="flex min-h-0 flex-1">
          <div ref={treeRef} className="min-w-0 flex-1 overflow-auto px-2 py-2" role="tree" aria-label="UI tree">
            {rows.length === 0 && <p className="px-2 py-3 text-[12px] text-muted">No node matches this filter.</p>}
            {rows.map(({ node, depth }) => (
              <Row
                key={node.id}
                node={node}
                depth={depth}
                open={filtering || expanded.has(node.id)}
                selected={node.id === selected}
                hovered={node.id === hoveredRow}
                onToggle={() => toggle(node.id)}
                onSelect={() => setSelected(node.id)}
                onHover={setHover}
              />
            ))}
          </div>
          {screen && (
            <div className="w-[320px] shrink-0 border-l border-line px-4 py-4">
              <ScreenPreview screen={screen} roots={roots} selected={current} hovered={hovered} onPick={pick} onHover={setHover} />
            </div>
          )}
          <aside className="w-[340px] shrink-0 overflow-auto border-l border-line px-4 py-4">
            {current ? (
              <Details node={current} />
            ) : (
              <p className="px-1.5 text-[12px] text-muted">Select a node to see its attributes.</p>
            )}
          </aside>
        </div>
      )}
    </div>
  );
}
