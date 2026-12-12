import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { invoke } from "../../lib/tauri";
import { StartingState, TestPlan } from "./TestPlan";
import type { Lab } from "./types";

describe("Lab test plans", () => {
  it("warns when a reset would discard the screen needed by a fragment", () => {
    const test = { path: "review.yaml", last: null, prerequisite: "Start at payment" };
    const html = renderToStaticMarkup(<StartingState test={test} variant="Use an empty cart" clearData />);
    expect(html).toMatch(/Start at payment.*Use an empty cart.*clears app data/);
    expect(renderToStaticMarkup(<StartingState test={test} />)).not.toContain("clears app data");
    expect(renderToStaticMarkup(<StartingState test={{ ...test, prerequisite: null }} clearData />)).toBe("");
  });

  it("shows the tapped label between two checks of the same element", async () => {
    const file = await invoke<string>("lab_create_map_test", {
      name: "shop/change-language",
      app: "com.example.shop",
      path: [
        { visible: "title", tap: { text: "Brasil" }, equals: "Choose a country" },
        { visible: "title", tap: null, equals: "Selecione seu país" },
      ],
    });
    const test = (await invoke<Lab>("lab_read")).tests.find((t) => t.path === file)!;
    expect(renderToStaticMarkup(<TestPlan test={test} />)).toMatch(/title.*Choose a country.*Tap.*Brasil.*title.*Selecione seu país/);
  });

  it("opens a mapped test for review with the checks in order and no run result", async () => {
    const name = "shop/check-order";
    const args = {
      name,
      app: "com.example.shop",
      path: [
        { visible: "catalog", tap: "open_cart", equals: null },
        { visible: "cart_total", tap: null, equals: "10 items" },
      ],
    };
    const file = await invoke<string>("lab_create_map_test", args);
    expect(file).toBe(".argent/e2e/shop/check-order.yaml");
    const lab = await invoke<Lab>("lab_read");
    const test = lab.tests.find((t) => t.path === file)!;
    expect(test.last).toBeNull();
    const html = renderToStaticMarkup(<TestPlan test={test} />);
    expect(html).toMatch(/Launch app.*com.example.shop.*catalog.*Then wait for idle.*Tap.*open_cart.*cart_total.*Check text.*10 items/);
    await expect(invoke("lab_create_map_test", args)).rejects.toThrow("already exists");
  });
});
