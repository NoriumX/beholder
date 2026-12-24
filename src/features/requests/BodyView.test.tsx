import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { BodyView } from "./BodyView";

function body(text: string, mime: string, truncated = false) {
  return renderToStaticMarkup(
    <BodyView label="Request body" body={{ text, mime, size: text.length, is_binary: false, truncated }} />,
  );
}

describe("BodyView", () => {
  it("shows the zero-byte captures emitted for requests without a body", () => {
    expect(body("", "application/json")).toContain("No body");
  });

  it("offers decoded form fields and raw text", () => {
    const html = body("name=Ana+Paz&item=1&item=2", "Application/X-Www-Form-Urlencoded; charset=utf-8");
    expect(html).toMatch(/>Ana Paz<.*>item<.*>1<.*>item<.*>2</);
    expect(html).toContain(">Raw<");
  });

  it("shows empty collections and unambiguous paths for array values", () => {
    const html = body('{"list":["one"],"a.b":{},"items":[]}', "application/json");
    expect(html).toContain('aria-label="Copy JSON path list[0]"');
    expect(html).toContain('aria-label="Copy JSON path [&quot;a.b&quot;]"');
    expect(html).toContain(">{}<");
    expect(html).toContain(">[]<");
  });

  it("keeps malformed and truncated payloads readable as text", () => {
    expect(body("{broken", "application/json")).toContain("{broken");
    const html = body("x=a+b", "application/x-www-form-urlencoded", true);
    expect(html).toContain("x=a+b");
    expect(html).toMatch(/truncated/i);
    expect(html).not.toContain(">Form<");
  });

  it("keeps long text selectable through its last character", () => {
    expect(body("x".repeat(5000) + "end", "text/plain")).toContain("xxxend");
  });
});
