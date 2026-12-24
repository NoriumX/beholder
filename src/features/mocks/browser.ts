import type { HttpExchange } from "../../store/types";
import { mockFor, rivals } from "./mocks";
import type { Mock, MockEntry, Reply } from "./types";

export const MOCK_COMMANDS = ["mocks_read", "mocks_save", "mocks_enable", "mocks_remove"];

let mocks: MockEntry[] = [];

export function browserReply(request: HttpExchange["request"], device: string): { id: string; reply: Mock | Reply } | null {
  const mock = mockFor(mocks.filter((m) => m.enabled && (m.devices.length === 0 || m.devices.includes(device))), { request } as HttpExchange);
  if (!mock) return null;
  const reply = mock.hits === 0 ? mock : (mock.then[mock.hits - 1] ?? mock.then[mock.then.length - 1] ?? mock);
  mock.hits += 1;
  return { id: mock.id, reply };
}

function put(mock: MockEntry) {
  const others = mocks.map((m) => (mock.enabled && rivals(m, mock) ? { ...m, enabled: false } : m));
  mocks = others.some((m) => m.id === mock.id) ? others.map((m) => (m.id === mock.id ? mock : m)) : [...others, mock];
}

export async function browserMocks(command: string, args: Record<string, unknown> = {}): Promise<unknown> {
  if (command === "mocks_read") return structuredClone(mocks);
  if (command === "mocks_save") for (const mock of args.mocks as Mock[]) put({ hits: 0, ...mock });
  const ids = (args.ids ?? []) as string[];
  if (command === "mocks_enable") {
    for (const mock of mocks.filter((m) => ids.includes(m.id))) put({ ...mock, enabled: Boolean(args.enabled), hits: args.enabled ? 0 : mock.hits });
  }
  if (command === "mocks_remove") mocks = mocks.filter((m) => !ids.includes(m.id));
  return undefined;
}
