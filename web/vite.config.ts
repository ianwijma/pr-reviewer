import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { fileURLToPath } from "node:url";
import type { Plugin } from "vite";
import { defineConfig } from "vitest/config";

/**
 * docs/designs/THEMING.md: the theme file must be the LAST stylesheet in <head>, so it wins every tie
 * against the bundled structure and base CSS. Vite injects its CSS link after the one in index.html, so
 * move the theme link to the very end once Vite is done. The link text stays byte for byte the same
 * (the server rewrites its href and the data-prr-theme attribute by string replace).
 */
function themeLinkLast(): Plugin {
  return {
    name: "prr-theme-link-last",
    transformIndexHtml: {
      order: "post",
      handler(html) {
        const re = /[ \t]*<link\b[^>]*\bid="prr-theme"[^>]*>[ \t]*\r?\n?/;
        const m = re.exec(html);
        if (!m) return html;
        const link = m[0].trim();
        return html.replace(re, "").replace("</head>", `  ${link}\n  </head>`);
      },
    },
  };
}

const trim = (p: string) => fileURLToPath(new URL(`./src/diff/trim/${p}`, import.meta.url));

// Build straight into the cli crate folder so rust-embed picks the UI up
// (docs/spikes/packaging.md P3).
export default defineConfig({
  plugins: [react(), tailwindcss(), themeLinkLast()],
  resolve: {
    // Shiki trim (spec 6.2, always on; spikes/diff-viewer/vite.config.ts): @pierre/diffs imports every Shiki
    // language and ~60 themes, plus two highlighter backends we never use. Replace those places with a fixed
    // language catalog, our single CSS-variable `prr` theme and stubs (src/diff/trim/*).
    alias: [
      { find: /^shiki\/langs$/, replacement: trim("langs.ts") },
      { find: /^@pierre\/theming\/themes$/, replacement: trim("themes.ts") },
      { find: /^@pierre\/highlights\/themes\/loader$/, replacement: trim("highlights-loader.ts") },
      { find: /^@pierre\/highlights$/, replacement: trim("backends-off.ts") },
      { find: /^shiki\/wasm$/, replacement: trim("backends-off.ts") },
      { find: /^shiki\/engine\/oniguruma$/, replacement: trim("backends-off.ts") },
    ],
  },
  // The app icon lives in ../assets (one file for the README, the favicon and the brand mark).
  server: { fs: { allow: [".."] } },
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
