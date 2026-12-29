import React from "react";
import ReactDOM from "react-dom/client";
import { QueryClientProvider } from "@tanstack/react-query";
import App from "./App";
import { invoke, isTauri } from "./lib/tauri";
import { queryClient } from "./lib/query";
import { applyTheme, loadTheme } from "./lib/theme/themes";
import "./styles/theme.css";

const { theme, accent, tint } = loadTheme();
applyTheme(theme, accent, tint);

document.documentElement.dataset.platform = /Mac/i.test(navigator.userAgent) ? "macos" : "other";

async function launch() {
  const pair = isTauri ? await invoke<string[] | null>("lab_ci_pair") : null;
  if (pair) {
    const summary = await import("./features/lab/regression").then(({ runPair }) => runPair(pair)).catch(() => null);
    await invoke("lab_ci_finish", { summary });
    return;
  }
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      <QueryClientProvider client={queryClient}>
        <App />
      </QueryClientProvider>
    </React.StrictMode>,
  );
}

void launch();
