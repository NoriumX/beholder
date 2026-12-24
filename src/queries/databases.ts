import { useCallback } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "../lib/tauri";
import type { AppProcess } from "../store/console-types";

export interface DbFile {
  name: string;
  size_bytes: number;
  has_wal: boolean;
}

export interface SnapshotInfo {
  revision: number;
  local_path: string;
  size_bytes: number;
  pulled_at_epoch_ms: number;
}

export interface TableSummary {
  name: string;
  row_count: number | null;
}

export interface TableColumn {
  name: string;
  decl_type: string | null;
  key?: string;
}

export interface TableSchema {
  name: string;
  row_count: number | null;
  columns: TableColumn[];
}

export interface TablePage {
  columns: TableColumn[];
  rows: Record<string, unknown>[];
  total_rows: number;
  offset: number;
  limit: number;
}

export type OrderDir = "asc" | "desc";

export interface TableOrder {
  col: string;
  dir: OrderDir;
}

export interface QueryResult {
  columns: string[];
  rows: unknown[][];
  row_count: number;
  truncated: boolean;
  elapsed_ms: number;
}

export interface MutationResult {
  local_only?: boolean;
  revision: number;
  changes: number;
  elapsed_ms: number;
}

export const DATABASES_STALE_MS = 30_000;

export function useAppPackagesQuery(serial: string, enabled: boolean) {
  return useQuery({
    queryKey: ["console-apps", serial],
    queryFn: () => invoke<AppProcess[]>("console_apps", { serial }),
    enabled,
    staleTime: DATABASES_STALE_MS,
  });
}

export function useAppDatabasesQuery(serial: string, pkg: string, enabled: boolean) {
  return useQuery({
    queryKey: ["app-databases", serial, pkg],
    queryFn: () => invoke<DbFile[]>("list_app_databases", { serial, package: pkg }),
    enabled,
    staleTime: DATABASES_STALE_MS,
  });
}

export function useDatabaseTablesQuery(
  serial: string,
  pkg: string,
  dbName: string,
  enabled: boolean,
) {
  return useQuery({
    queryKey: ["db-tables", serial, pkg, dbName],
    queryFn: () => invoke<TableSummary[]>("database_tables", { serial, package: pkg, dbName }),
    enabled,
    staleTime: DATABASES_STALE_MS,
  });
}

export function useDatabaseSchemaQuery(
  serial: string,
  pkg: string,
  dbName: string,
  enabled: boolean,
) {
  return useQuery({
    queryKey: ["db-schema", serial, pkg, dbName],
    queryFn: () => invoke<TableSchema[]>("database_schema", { serial, package: pkg, dbName }),
    enabled,
    staleTime: Infinity,
  });
}

export function usePullSnapshot() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (vars: { serial: string; pkg: string; dbName: string }) =>
      invoke<SnapshotInfo>("pull_database_snapshot", {
        serial: vars.serial,
        package: vars.pkg,
        dbName: vars.dbName,
      }),
    onSuccess: (_info, vars) => {
      void queryClient.invalidateQueries({
        queryKey: ["app-databases", vars.serial, vars.pkg],
      });
      void queryClient.invalidateQueries({
        queryKey: ["db-tables", vars.serial, vars.pkg, vars.dbName],
      });
      void queryClient.invalidateQueries({
        queryKey: ["db-schema", vars.serial, vars.pkg, vars.dbName],
      });
    },
  });
}

export function useDeleteSnapshot() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (vars: { serial: string; pkg: string; dbName: string }) =>
      invoke<boolean>("delete_snapshot", {
        serial: vars.serial,
        package: vars.pkg,
        dbName: vars.dbName,
      }),
    onSuccess: (_deleted, vars) => {
      void queryClient.invalidateQueries({
        queryKey: ["app-databases", vars.serial, vars.pkg],
      });
      void queryClient.invalidateQueries({
        queryKey: ["db-tables", vars.serial, vars.pkg, vars.dbName],
      });
      void queryClient.invalidateQueries({
        queryKey: ["db-schema", vars.serial, vars.pkg, vars.dbName],
      });
    },
  });
}

export function useRunDbQuery() {
  return useMutation({
    mutationFn: (vars: { serial: string; pkg: string; dbName: string; sql: string }) =>
      invoke<QueryResult>("run_db_query", {
        serial: vars.serial,
        package: vars.pkg,
        dbName: vars.dbName,
        sql: vars.sql,
      }),
  });
}

export function useRunDbMutation() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (vars: { serial: string; pkg: string; dbName: string; revision: number; sql: string }) =>
      invoke<MutationResult>("run_db_mutation", {
        serial: vars.serial,
        revision: vars.revision,
        package: vars.pkg,
        dbName: vars.dbName,
        sql: vars.sql,
      }),
    onSuccess: (_res, vars) => {
      void queryClient.invalidateQueries({
        queryKey: ["db-tables", vars.serial, vars.pkg, vars.dbName],
      });
      void queryClient.invalidateQueries({
        queryKey: ["db-schema", vars.serial, vars.pkg, vars.dbName],
      });
    },
  });
}

export function useApplyDbToDevice() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (vars: { serial: string; avd: string | null; pkg: string; dbName: string; revision: number }) =>
      invoke<void>("apply_db_to_device", {
        serial: vars.serial,
        avd: vars.avd,
        revision: vars.revision,
        package: vars.pkg,
        dbName: vars.dbName,
      }),
    onSuccess: (_res, vars) => {
      void queryClient.invalidateQueries({
        queryKey: ["db-tables", vars.serial, vars.pkg, vars.dbName],
      });
      void queryClient.invalidateQueries({
        queryKey: ["db-schema", vars.serial, vars.pkg, vars.dbName],
      });
    },
  });
}

export function useInvalidateDatabases(serial: string, pkg: string | null) {
  const queryClient = useQueryClient();
  return useCallback(() => {
    const targets = [queryClient.invalidateQueries({ queryKey: ["console-apps", serial] })];
    if (pkg != null) {
      targets.push(
        queryClient.invalidateQueries({ queryKey: ["app-databases", serial, pkg] }),
      );
    }
    return Promise.all(targets);
  }, [queryClient, serial, pkg]);
}
