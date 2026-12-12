import { configDefaults, defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  test: {
    css: { include: [/theme\.css/] },
    exclude: [...configDefaults.exclude, "**/.claude/worktrees/**"],
  },
  server: {
    watch: { ignored: ["**/.claude/worktrees/**", "**/target/**"] },
    port: 1420,
    strictPort: true,
  },
});
