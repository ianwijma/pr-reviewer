import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

// Build straight into the cli crate folder so rust-embed picks the UI up
// (docs/spikes/packaging.md P3).
export default defineConfig({
  plugins: [react(), tailwindcss()],
  build: {
    outDir: "../crates/cli/ui-dist",
    emptyOutDir: true,
  },
  test: {
    environment: "jsdom",
    globals: true,
    setupFiles: ["./src/test-setup.ts"],
    include: ["src/**/*.test.{ts,tsx}"],
  },
});
