import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { EnvironmentEditor, ProfileEditor } from "./LabEditor";
import type { Lab } from "./types";

const lab: Lab = { dir: "/lab", problems: [], running: null, tests: [], matrices: [] };
const env = { file: "environments/shop-qa.toml", app: "dev.sample", mocks: "Errors", routes: ["orders"] };
const html = (element: ReactElement) => renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>{element}</QueryClientProvider>);

describe("the editors", () => {
  it("say what is missing next to the button that is off", () => {
    for (const page of [html(<EnvironmentEditor lab={lab} base={env} onClose={vi.fn()} onSaved={vi.fn()} />), html(<ProfileEditor lab={lab} onClose={vi.fn()} onSaved={vi.fn()} />)]) {
      const [, reason] = page.match(/<button type="submit"[^>]*aria-describedby="([^"]+)"[^>]*disabled/) ?? page.match(/<button type="submit"[^>]*disabled[^>]*aria-describedby="([^"]+)"/) ?? [];
      expect(reason).toBeTruthy();
      expect(page).toMatch(new RegExp(`id="${reason}"[^>]*>Give it a name<`));
    }
  });

  it("open an environment with its name, its mocks and its local service", () => {
    const page = html(<EnvironmentEditor lab={lab} before={env} onClose={vi.fn()} onSaved={vi.fn()} />);
    expect(page).toContain('value="Shop QA"');
    expect(page.match(/type="checkbox"[^>]*checked=""/g)).toHaveLength(2);
    expect(page).toContain("Your mocks answer first, then the local service.");
    expect(page).not.toMatch(/<button type="submit"[^>]*disabled=""/);
  });
});
