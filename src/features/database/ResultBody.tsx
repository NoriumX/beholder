import { Database, Loader2 } from "lucide-react";
import { EmptyState } from "../../components/ui/primitives";
import { ErrorBox } from "../../components/ui/ErrorBox";
import type { QueryResult, TableOrder } from "../../queries/databases";
import { copyText } from "./clipboard";
import { queryResultToPage } from "./dbdisplay";

import { TableGrid } from "./TableGrid";

export function ResultBody({
  queryError,
  tabRunning,
  result,
  selectedDb,
  offset,
  order,
  onSort,
  onFilter,
  editing,
  onCommitCell,
  onDeleteRow,
}: {
  queryError: string | null;
  tabRunning: boolean;
  result: QueryResult | null;
  selectedDb: string | null;
  offset: number;
  order?: TableOrder | null;
  onSort?: (col: string) => void;
  onFilter?: (col: string, value: unknown, exclude: boolean) => void;
  editing: boolean;
  onCommitCell: (col: string, value: number | string | null, rowid: number) => Promise<boolean>;
  onDeleteRow: (rowid: number) => void;
}) {
  return queryError != null ? (
    <div className="p-3">
      <ErrorBox message={queryError} />
    </div>
  ) : tabRunning ? (
    <div className="flex h-full items-center justify-center">
      <Loader2 size={16} className="animate-spin text-accent" />
    </div>
  ) : result == null ? (
    <EmptyState
      icon={<Database size={20} />}
      title="Run a query or select a table"
      hint={`Select a table in ${selectedDb} to generate and run a SELECT query.`}
    />
  ) : result.rows.length === 0 ? (
    <EmptyState title="No rows" hint="The query ran successfully and returned nothing" />
  ) : (
    <TableGrid
      page={queryResultToPage(result)}
      offsetBase={offset}
      order={order}
      onSort={onSort}
      onFilter={onFilter}
      editing={editing}
      onCommitCell={onCommitCell}
      onDeleteRow={onDeleteRow}
      copyText={copyText}
    />
  );
}
