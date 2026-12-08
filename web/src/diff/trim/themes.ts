// Replaces `@pierre/theming/themes` (Pierre + ~60 Shiki themes) with the single `prr` theme (spec 6.3):
// token colours are CSS variables, so the active prr theme and mode recolour the code with no re-highlight.
// The library only calls `themes.getTheme(name)?.load()`.
import { prrShikiTheme } from "../prrTheme";

type Descriptor = { name: string; colorScheme: "light" | "dark"; load: () => Promise<unknown> };

const descriptors: Record<string, Descriptor> = {
  prr: {
    name: "prr",
    colorScheme: "light",
    load: async () => prrShikiTheme,
  },
};

export const themes = {
  getTheme: (name: string) => descriptors[name],
  getThemes: () => Object.values(descriptors),
  getThemeNames: () => Object.keys(descriptors),
  hasTheme: (name: string) => name in descriptors,
};
