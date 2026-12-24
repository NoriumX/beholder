import type { Header } from "../../store/types";

export function requestQuery(url: string): string {
  return url.match(/^[^?#]*(\?[^#]*)/)?.[1] ?? "";
}

export function fieldsFromParams(encoded: string): Header[] {
  return Array.from(new URLSearchParams(encoded), ([name, value]) => ({ name, value }));
}
