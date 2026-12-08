import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { fileURLToPath } from "node:url";

const trim = (p: string) => fileURLToPath(new URL(`./src/trim/${p}`, import.meta.url));

// TRIM=1: replace the places where @pierre/diffs pulls in every Shiki language
// and theme (and the two non-default highlighter backends) with small fixed
// catalogs / stubs (see src/trim/*). Result: dist 11.8 MB -> 3.5 MB.
export default defineConfig({
  plugins: [react()],
  resolve: {
    alias: process.env.TRIM
      ? [
          { find: /^shiki\/langs$/, replacement: trim("langs.ts") },
          { find: /^@pierre\/theming\/themes$/, replacement: trim("themes.ts") },
          { find: /^@pierre\/highlights\/themes\/loader$/, replacement: trim("highlights-loader.ts") },
          { find: /^@pierre\/highlights$/, replacement: trim("backends-off.ts") },
          { find: /^shiki\/wasm$/, replacement: trim("backends-off.ts") },
          { find: /^shiki\/engine\/oniguruma$/, replacement: trim("backends-off.ts") },
        ]
      : [],
  },
});
