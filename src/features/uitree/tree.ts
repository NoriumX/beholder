import type { TreeNode, TreeRow, UiNode } from "./types";

export function withIds(nodes: UiNode[], prefix = ""): TreeNode[] {
  return nodes.map((node, index) => {
    const id = prefix ? `${prefix}.${index}` : String(index);
    return { ...node, id, children: withIds(node.children, id) };
  });
}

export function unnamedControls(roots: TreeNode[]) {
  const issues: TreeNode[] = [];
  function visit(node: TreeNode): boolean {
    let named = Boolean(node.text.trim() || node.contentDesc.trim());
    for (const child of node.children) {
      if (visit(child) && !child.clickable) named = true;
    }
    if (node.enabled && node.clickable && !named) issues.push(node);
    return named;
  }
  roots.forEach(visit);
  return issues;
}

export function shortClass(name: string): string {
  const at = name.lastIndexOf(".");
  return at === -1 ? name : name.slice(at + 1);
}

export function shortId(resourceId: string): string {
  const at = resourceId.indexOf(":id/");
  return at === -1 ? resourceId : resourceId.slice(at + 4);
}

export function matches(node: TreeNode, query: string): boolean {
  const needle = query.trim().toLowerCase();
  if (!needle) return true;
  return [node.class, node.resourceId, node.text, node.contentDesc, node.package].some((field) =>
    field.toLowerCase().includes(needle),
  );
}

export function filterTree(nodes: TreeNode[], query: string): TreeNode[] {
  if (!query.trim()) return nodes;
  const out: TreeNode[] = [];
  for (const node of nodes) {
    const children = filterTree(node.children, query);
    if (children.length > 0 || matches(node, query)) out.push({ ...node, children });
  }
  return out;
}

export function defaultExpanded(nodes: TreeNode[], depth = 2): Set<string> {
  const open = new Set<string>();
  const walk = (list: TreeNode[], level: number) => {
    for (const node of list) {
      if (node.children.length === 0 || level >= depth) continue;
      open.add(node.id);
      walk(node.children, level + 1);
    }
  };
  walk(nodes, 0);
  return open;
}

export function visibleRows(nodes: TreeNode[], expanded: Set<string>, openAll: boolean): TreeRow[] {
  const rows: TreeRow[] = [];
  const walk = (list: TreeNode[], depth: number) => {
    for (const node of list) {
      rows.push({ node, depth });
      if (node.children.length > 0 && (openAll || expanded.has(node.id))) walk(node.children, depth + 1);
    }
  };
  walk(nodes, 0);
  return rows;
}

export function findNode(nodes: TreeNode[], id: string | null): TreeNode | null {
  if (!id) return null;
  for (const node of nodes) {
    if (node.id === id) return node;
    const found = findNode(node.children, id);
    if (found) return found;
  }
  return null;
}

export function countNodes(nodes: TreeNode[]): number {
  return nodes.reduce((sum, node) => sum + 1 + countNodes(node.children), 0);
}

export function rowLabel(node: TreeNode): string {
  return node.text || node.contentDesc || shortId(node.resourceId);
}

export function formatBounds(bounds: [number, number, number, number]): string {
  const [left, top, right, bottom] = bounds;
  return `[${left},${top}][${right},${bottom}] ${right - left}x${bottom - top}`;
}

function area([left, top, right, bottom]: [number, number, number, number]): number {
  return Math.max(0, right - left) * Math.max(0, bottom - top);
}

export function nodeAt(nodes: TreeNode[], x: number, y: number): TreeNode | null {
  let best: TreeNode | null = null;
  const walk = (list: TreeNode[]) => {
    for (const node of list) {
      const [left, top, right, bottom] = node.bounds;
      if (x >= left && x < right && y >= top && y < bottom && area(node.bounds) > 0) {
        if (!best || area(node.bounds) <= area(best.bounds)) best = node;
      }
      walk(node.children);
    }
  };
  walk(nodes);
  return best;
}

export function ancestorIds(id: string): string[] {
  const parts = id.split(".");
  return parts.slice(0, -1).map((_, i) => parts.slice(0, i + 1).join("."));
}

export function meaningful(node: TreeNode): boolean {
  return Boolean(node.text || node.contentDesc || node.resourceId || node.clickable || node.scrollable || node.checked || node.focused);
}

export function compactTree(nodes: TreeNode[]): TreeNode[] {
  return nodes.flatMap((node) => {
    const children = compactTree(node.children);
    return meaningful(node) ? [{ ...node, children }] : children;
  });
}

export type NodeKind = "text" | "button" | "input" | "image" | "list" | "toggle" | "view";

export function nodeKind(node: TreeNode): NodeKind {
  const name = shortClass(node.class).toLowerCase();
  if (name.includes("edittext") || name.includes("input")) return "input";
  if (node.scrollable || /recycler|listview|scrollview|pager/.test(name)) return "list";
  if (/switch|checkbox|radio|toggle/.test(name)) return "toggle";
  if (name.includes("button") || node.clickable) return "button";
  if (/image|svg/.test(name)) return "image";
  if (name.includes("text") || node.text) return "text";
  return "view";
}
