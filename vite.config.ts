import { fileURLToPath } from "node:url";
import { defineConfig } from "vitest/config";

const here = (path: string) => fileURLToPath(new URL(path, import.meta.url));

// Every ARC window is its own HTML entry point (ADR-0008).
export default defineConfig({
  root: here("./frontend"),
  clearScreen: false,
  resolve: {
    alias: { "@contracts": here("./shared/contracts/generated") },
  },
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**", "**/target/**"] },
  },
  build: {
    outDir: here("./dist"),
    emptyOutDir: true,
    target: "es2022",
    rollupOptions: {
      input: {
        studio: here("./frontend/studio.html"),
        dock: here("./frontend/dock.html"),
        preview: here("./frontend/preview.html"),
        panel: here("./frontend/panel.html"),
      },
    },
  },
  test: {
    include: ["src/**/*.test.ts"],
    environment: "node",
  },
});
