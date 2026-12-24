import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { TestAccount } from "./TestAccount";

const env = { file: "environments/test-qa-br.toml", app: "com.example.shop" };
const login = ["TEST_QA_BR_USER", "TEST_QA_BR_PASSWORD"];

function render(secrets: string[], saved: string[]) {
  return renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <TestAccount env={{ ...env, secrets }} saved={saved} />
    </QueryClientProvider>,
  );
}

describe("Test account", () => {
  it("masks both inputs and never displays the legacy employee number", () => {
    const view = render(["123456"], [login[0]]);
    expect(view).not.toContain("123456");
    expect(view.match(/type="password"/g)).toHaveLength(2);
    expect(view).toContain("User ID · TEST_QA_BR_USER");
    expect(view).toContain("Password · TEST_QA_BR_PASSWORD");
    expect(view).toContain("Missing");
    expect(view).toMatch(/<button[^>]* disabled=""[^>]*>Unlink unsupported names/);
  });

  it("allows explicit unlinking once both values are saved without implying a verified login", () => {
    const view = render(["123456", ...login], login);
    expect(view).toMatch(/<button(?![^>]* disabled=)[^>]*>Unlink unsupported names/);
    expect(view).toContain("still needs a sign-in test");
    expect(render(login, login)).not.toContain("Unlink unsupported names");
  });
});
