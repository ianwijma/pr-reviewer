// Replaces `@pierre/theming/themes` (Pierre + ~60 Shiki themes) with two themes.
// The library only calls `themes.getTheme(name)?.load()`.
type Descriptor = { name: string; colorScheme: "light" | "dark"; load: () => Promise<unknown> };

const descriptors: Record<string, Descriptor> = {
  "pierre-dark": {
    name: "pierre-dark",
    colorScheme: "dark",
    load: () => import("@pierre/theme/pierre-dark"),
  },
  "pierre-light": {
    name: "pierre-light",
    colorScheme: "light",
    load: () => import("@pierre/theme/pierre-light"),
  },
};

export const themes = {
  getTheme: (name: string) => descriptors[name],
  getThemes: () => Object.values(descriptors),
  getThemeNames: () => Object.keys(descriptors),
  hasTheme: (name: string) => name in descriptors,
};
