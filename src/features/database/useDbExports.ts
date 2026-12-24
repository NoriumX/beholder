import { useState } from "react";
import { invoke } from "../../lib/tauri";
import { qError } from "../../lib/query";
import { toast } from "../../components/ui/toast";
import type { QueryResult } from "../../queries/databases";
import { copyText } from "./clipboard";
import { formatRowCount, joinExportPath } from "./dbdisplay";
import { exportBaseName, formatCsv, formatMarkdownTable } from "./queryResults";

export function useDbExports({
  serial,
  pkg,
  selectedDb,
  result,
}: {
  serial: string;
  pkg: string | null;
  selectedDb: string | null;
  result: QueryResult | null;
}) {
  const [exporting, setExporting] = useState(false);
  const [exportingResult, setExportingResult] = useState(false);

  async function onCopyResult() {
    if (result == null) return;
    const markdown = formatMarkdownTable(result.columns, result.rows);
    if (await copyText(markdown)) {
      toast(`Copied ${formatRowCount(result.rows.length)} rows as Markdown`);
    } else {
      toast("Copy failed: clipboard unavailable", "danger");
    }
  }

  async function onExportResult() {
    if (result == null || exportingResult) return;
    setExportingResult(true);
    try {
      const { save } = await import("@tauri-apps/plugin-dialog");
      const dest = await save({
        filters: [
          { name: "Markdown", extensions: ["md"] },
          { name: "CSV", extensions: ["csv"] },
        ],
        defaultPath: exportBaseName(),
      });
      if (typeof dest !== "string") return;
      const content = dest.toLowerCase().endsWith(".csv")
        ? formatCsv(result.columns, result.rows)
        : formatMarkdownTable(result.columns, result.rows);
      await invoke("export_query_text", { destPath: dest, content });
      toast(`Exported to ${dest}`);
    } catch (e) {
      toast(qError(e) ?? String(e), "danger");
    } finally {
      setExportingResult(false);
    }
  }

  async function onRevealDb(name: string) {
    if (serial === "" || pkg == null) return;
    try {
      await invoke("reveal_snapshot", { serial, package: pkg, dbName: name });
    } catch (e) {
      toast(qError(e) ?? String(e), "danger");
    }
  }

  async function onExport() {
    if (serial === "" || pkg == null || selectedDb == null || exporting) return;
    setExporting(true);
    try {
      const { open } = await import("@tauri-apps/plugin-dialog");
      const dir = await open({ directory: true, title: `Export ${selectedDb} to folder` });
      if (typeof dir !== "string") return;
      const dest = joinExportPath(dir, selectedDb);
      await invoke("export_snapshot", {
        serial,
        package: pkg,
        dbName: selectedDb,
        destPath: dest,
      });
      toast(`Exported to ${dest}`);
    } catch (e) {
      toast(qError(e) ?? String(e), "danger");
    } finally {
      setExporting(false);
    }
  }

  return { exporting, exportingResult, onCopyResult, onExportResult, onRevealDb, onExport };
}
