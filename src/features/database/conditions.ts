import type { TableOrder } from "../../queries/databases";
import { prefillQuery } from "./dbdisplay";
import { cellLiteral, quoteIdent } from "./writes";

export const operators = ["contains", "equals", "not equal", "greater than", "less than", "is null", "is not null"] as const;

export interface TableFilter {
  column: string;
  op: typeof operators[number];
  value: string | number;
}

export interface TableControls {
  fields?: string[];
  search?: string;
  order?: TableOrder | null;
}

export function toggleField(columns: string[], fields: string[] | undefined, name: string) {
  const visible = fields ?? columns;
  if (visible.length === 1 && visible[0] === name) return fields;
  const next = columns.filter((col) => col === name ? !visible.includes(col) : visible.includes(col));
  return next.length === columns.length ? undefined : next;
}

export function cellFilter(column: string, value: unknown, exclude: boolean): TableFilter {
  if (value == null) return { column, op: exclude ? "is not null" : "is null", value: "" };
  return { column, op: exclude ? "not equal" : "equals", value: typeof value === "number" ? value : String(value) };
}

export function needsValue(op: TableFilter["op"]) {
  return op !== "is null" && op !== "is not null";
}

function contains(col: string, value: string) {
  return `instr(lower(CAST(${col} AS TEXT)), lower(${value})) > 0`;
}

function predicate(filter: TableFilter) {
  const col = quoteIdent(filter.column);
  const value = cellLiteral(filter.value);
  switch (filter.op) {
    case "is null": return `${col} IS NULL`;
    case "is not null": return `${col} IS NOT NULL`;
    case "contains": return contains(col, value);
    case "equals": return `${col} = ${value}`;
    case "not equal": return `${col} IS NOT ${value}`;
    case "greater than": return `${col} > ${value}`;
    case "less than": return `${col} < ${value}`;
  }
}

export function filteredQuery(table: string, editing: boolean, filters: TableFilter[], controls: TableControls = {}, columns: string[] = []) {
  const { fields, search, order } = controls;
  const selection = fields?.length ? fields.map(quoteIdent).join(", ") : "*";
  const predicates = filters.map(predicate);
  if (search && columns.length) {
    const value = cellLiteral(search);
    predicates.push(`(${columns.map((col) => contains(quoteIdent(col), value)).join(" OR ")})`);
  }
  const where = predicates.length ? `\nWHERE ${predicates.join("\n  AND ")}` : "";
  const sort = order ? `\nORDER BY ${quoteIdent(order.col)} ${order.dir === "desc" ? "DESC" : "ASC"}` : "";
  return prefillQuery(table, editing, selection) + where + sort;
}
