import type { HttpExchange } from "../../store/types";
import { mockFor } from "./mocks";
import type { Mock, MockEntry, Reply } from "./types";

export const MOCK_COMMANDS = ["mocks_read", "mock_save", "mock_enable", "mock_remove", "mocks_off"];

let mocks: MockEntry[] = [];

export function browserReply(request: HttpExchange["request"]): { id: string; reply: Mock | Reply } | null {
  const mock = mockFor(mocks.filter((m) => m.enabled), { request } as HttpExchange);
  if (!mock) return null;
  const reply = mock.hits === 0 ? mock : (mock.then[mock.hits - 1] ?? mock.then[mock.then.length - 1] ?? mock);
  mock.hits += 1;
  return { id: mock.id, reply };
}

export async function browserMocks(command: string, args: Record<string, unknown> = {}): Promise<unknown> {
  if (command === "mocks_read") return structuredClone(mocks);
  if (command === "mock_save") {
    const mock = { ...(args.mock as Mock), hits: 0 };
    mocks = mocks.some((m) => m.id === mock.id) ? mocks.map((m) => (m.id === mock.id ? mock : m)) : [...mocks, mock];
  }
  if (command === "mock_enable") mocks = mocks.map((m) => (m.id === args.id ? { ...m, enabled: Boolean(args.enabled), hits: args.enabled ? 0 : m.hits } : m));
  if (command === "mock_remove") mocks = mocks.filter((m) => m.id !== args.id);
  if (command === "mocks_off") mocks = mocks.map((m) => ({ ...m, enabled: false }));
  return undefined;
}
