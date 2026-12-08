import { defineConfig } from "vite";

// Build straight into the cli crate folder so the UI is part of the crate
// (needed for `cargo package` / crates.io; see docs/spikes/packaging.md P3).
export default defineConfig({
  build: {
    outDir: "../crates/cli/ui-dist",
    emptyOutDir: true,
  },
});
