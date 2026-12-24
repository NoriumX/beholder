import type { TableOrder } from "../../queries/databases";

export interface TableSource {
  serial: string;
  package: string;
  dbName: string;
  table: string;
}

export interface BrowseState {
  page: number;
  search: string;
  order: TableOrder | null;
}

export const initialBrowse: BrowseState = { page: 0, search: "", order: null };

export function sortTable(state: BrowseState, col: string): BrowseState {
  const current = state.order?.col === col ? state.order.dir : null;
  const order: TableOrder | null = current === "desc" ? null : { col, dir: current === "asc" ? "desc" : "asc" };
  return { ...state, page: 0, order };
}

export function tableRequest(source: TableSource, state: BrowseState) {
  return {
    ...source,
    page: state.page,
    pageSize: 100,
    search: state.search.trim() || null,
    orderBy: state.order?.col ?? null,
    orderDir: state.order?.dir ?? null,
  };
}
