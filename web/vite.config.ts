import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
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

// Build straight into the cli crate folder so rust-embed picks the UI up
// (docs/spikes/packaging.md P3).
export default defineConfig({
  plugins: [react(), tailwindcss(), themeLinkLast()],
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
