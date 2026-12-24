import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { ScreenDetails } from "./ScreenDetails";
import { screenRequestsQueryKey } from "../../queries/screenmap";
import { map } from "./fixtures";

function render(live: boolean, ids: number[] | undefined, unresolved?: [number, number][]): string {
  const client = new QueryClient();
  if (ids) client.setQueryData(screenRequestsQueryKey(map.app, "HOME"), ids);
  const screen = { ...map.screens.find((s) => s.name === "HOME")!, unresolved };
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <ScreenDetails map={map} screen={screen} steps={undefined} now={1_000_000} live={live} />
    </QueryClientProvider>,
  );
}

describe("requests made here", () => {
  it("shows the count on the button", () => {
    expect(render(true, [4, 5, 6])).toContain("Open 3 requests made here");
    expect(render(true, [4])).toContain("Open 1 request made here");
  });

  it("is hidden when the map is not live", () => {
    const html = render(false, [4, 5]);
    expect(html).not.toContain("requests made here");
    expect(html).not.toContain("No requests made here");
  });

  it("is disabled when there are none", () => {
    const html = render(true, []);
    expect(html).toMatch(/<button[^>]*disabled[^>]*>.*No requests made here/);
    expect(render(true, undefined)).toContain("No requests made here");
  });
});

describe("taps with no element", () => {
  it("counts them and says what to do", () => {
    const html = render(false, undefined, [
      [0.2, 0.3],
      [0.5, 0.6],
    ]);
    expect(html).toContain("2 taps landed where no element could be named");
    expect(html).toContain("Add a testID");
  });

  it("is hidden when every tap was resolved", () => {
    expect(render(false, undefined)).not.toContain("Taps with no element");
    expect(render(false, undefined, [])).not.toContain("Taps with no element");
  });
});
