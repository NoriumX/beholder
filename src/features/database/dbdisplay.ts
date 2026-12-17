import type {
  DbFile,
  QueryResult,
  TableColumn,
  TablePage,
  TableSummary,
  TableSchema,
} from "../../queries/databases";

const BLOB_MARKER_RE = /^<\d+ bytes>$/;

export type CellKind = "null" | "number" | "blob" | "text";

export interface CellDisplay {
  kind: CellKind;
  text: string;
}

export function humanizeSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export function sortDatabases(dbs: DbFile[]): DbFile[] {
  return [...dbs].sort((a, b) => a.name.localeCompare(b.name));
}

export function filterTables<T extends TableSummary & Partial<Pick<TableSchema, "columns">>>(
  tables: T[], query: string, nonempty = false, largest = false,
): T[] {
  const q = query.trim().toLowerCase();
  const matches = tables.filter((t) => (!nonempty || t.row_count !== 0) &&
    (!q || t.name.toLowerCase().includes(q) || t.columns?.some((col) => col.name.toLowerCase().includes(q))));
  return largest ? matches.sort((a, b) => (b.row_count ?? -1) - (a.row_count ?? -1)) : matches;
}

export function shortPackage(pkg: string): string {
  const parts = pkg.split(".");
  return parts[parts.length - 1] || pkg;
}

export function classifyCell(value: unknown): CellDisplay {
  if (value == null) return { kind: "null", text: "null" };
  if (typeof value === "number") return { kind: "number", text: String(value) };
  if (typeof value === "string") {
    if (BLOB_MARKER_RE.test(value)) return { kind: "blob", text: value };
    return { kind: "text", text: value };
  }
  return { kind: "text", text: String(value) };
}

export function columnKey(col: TableColumn): string {
  return col.key ?? col.name;
}

export function columnTitle(col: TableColumn): string {
  return col.decl_type ? `${col.name} · ${col.decl_type}` : col.name;
}

export function formatRowCount(n: number | null): string {
  return n == null ? "?" : n.toLocaleString("en-US");
}

export function formatPulledAt(epochMs: number): string {
  const d = new Date(epochMs);
  const hh = String(d.getHours()).padStart(2, "0");
  const mm = String(d.getMinutes()).padStart(2, "0");
  const ss = String(d.getSeconds()).padStart(2, "0");
  return `${hh}:${mm}:${ss}`;
}

export function snapshotKey(serial: string, pkg: string, dbName: string): string {
  return `${serial}\u0000${pkg}\u0000${dbName}`;
}

export function joinExportPath(dir: string, fileName: string): string {
  const trimmed = dir.endsWith("/") || dir.endsWith("\\") ? dir.slice(0, -1) : dir;
  return `${trimmed}/${fileName}`;
}

export function prefillQuery(tableName: string | null, includeRowid = false, selection = "*"): string {
  if (tableName == null) return "";
  const quoted = `"${tableName.replace(/"/g, '""')}"`;
  return `SELECT ${includeRowid ? "rowid AS rowid, " : ""}${selection} FROM ${quoted}`;
}

export function pickRunText(fullText: string, selection: string): string {
  const trimmed = selection.trim();
  return trimmed === "" ? fullText : trimmed;
}

export function pushHistory(history: string[], sql: string, cap = 10): string[] {
  const trimmed = sql.trim();
  if (trimmed === "") return history;
  return [trimmed, ...history.filter((h) => h !== trimmed)].slice(0, cap);
}

export function queryResultToPage(result: QueryResult): TablePage {
  return {
    columns: result.columns.map((name, i) => ({ name, decl_type: null, key: String(i) })),
    rows: result.rows.map((cells) =>
      Object.fromEntries(result.columns.map((_, i) => [String(i), cells[i]])),
    ),
    total_rows: result.row_count,
    offset: 0,
    limit: result.row_count,
  };
}
