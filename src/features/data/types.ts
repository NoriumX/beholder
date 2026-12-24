export interface Reply {
  status: number;
  json: string;
  lost: boolean;
  base: boolean;
}

export interface Answer {
  id: string;
  method: string;
  path: string;
  query: Record<string, string>;
  host: string | null;
  body_contains: string | null;
  status: number;
  json: string;
  lost: boolean;
  then: Reply[];
  enabled: boolean;
}

export interface DataState {
  name: string;
  title: string;
  about: string;
  group: string;
  changes: Answer[];
}

export interface DataFolder {
  dir: string | null;
  exists: boolean;
  hosts: string[];
  base: Answer[];
  states: DataState[];
  problems: { file: string; error: string }[];
}

export interface UnknownRequest {
  method: string;
  host: string;
  path: string;
}

export interface DataInUse {
  serial: string;
  stale: boolean;
  name: string;
  unknown: UnknownRequest[];
  unused: string[];
}
