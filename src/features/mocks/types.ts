export interface Reply {
  status: number;
  json: string;
  lost: boolean;
  delay_ms?: number;
  base: boolean;
}

export interface Mock {
  id: string;
  method: string;
  path: string;
  query: Record<string, string>;
  host: string | null;
  body_contains: string | null;
  status: number;
  json: string;
  lost: boolean;
  delay_ms?: number;
  then: Reply[];
  devices: string[];
  group: string | null;
  enabled: boolean;
}

export type MockEntry = Mock & { hits: number };
