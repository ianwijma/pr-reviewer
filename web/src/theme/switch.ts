import {
  createContext,
  createElement,
  useCallback,
  useContext,
  useMemo,
  useState,
  type ReactNode,
} from "react";

export type Mode = "light" | "dark" | "system";

export interface ThemeSettings {
  theme: string;
  modes: Record<string, Mode>;
}

export const builtinThemes: ReadonlyArray<{ id: string; name: string }> = [
  { id: "aqua", name: "Aqua" },
  { id: "arc", name: "Arc" },
  { id: "chatgpt", name: "ChatGPT" },
  { id: "cursor", name: "Cursor" },
  { id: "discord", name: "Discord" },
  { id: "gmail", name: "Gmail" },
  { id: "gnome", name: "GNOME" },
  { id: "kde", name: "KDE Plasma 6" },
  { id: "linear", name: "Linear" },
  { id: "raycast", name: "Raycast" },
  { id: "win95", name: "Windows 95" },
];

const LINK_ID = "prr-theme";
const MODES: readonly Mode[] = ["light", "dark", "system"];

/** `user:<file>` maps to /themes/user/<file>; anything else is a built-in id. */
export function themeHref(id: string): string {
  if (id.startsWith("user:")) return `/themes/user/${id.slice("user:".length)}`;
  return `/themes/${id}.css`;
}

export function nextMode(mode: Mode): Mode {
  return MODES[(MODES.indexOf(mode) + 1) % MODES.length] ?? "system";
}

export function modeFor(modes: Record<string, Mode> | undefined, themeId: string): Mode {
  const m = modes?.[themeId];
  return m === "light" || m === "dark" || m === "system" ? m : "system";
}

/**
 * The theme link must be the last stylesheet in <head> (THEMING.md). The build moves it there; this covers
 * `vite dev`, where style tags are injected after load. A no-op when it is already last.
 */
export function keepThemeLast(): void {
  const link = document.getElementById(LINK_ID);
  if (link && link.parentElement === document.head && document.head.lastElementChild !== link) {
    document.head.appendChild(link);
  }
}

/** Point the single theme link at themeHref and set or clear data-theme. */
export function applyTheme(href: string, mode: Mode): void {
  let link = document.getElementById(LINK_ID) as HTMLLinkElement | null;
  if (!link) {
    link = document.createElement("link");
    link.id = LINK_ID;
    link.rel = "stylesheet";
    document.head.appendChild(link);
  }
  if (link.getAttribute("href") !== href) link.setAttribute("href", href);
  const root = document.documentElement;
  if (mode === "system") root.removeAttribute("data-theme");
  else root.setAttribute("data-theme", mode);
}

export interface ThemeContextValue {
  theme: string;
  mode: Mode;
  setTheme: (id: string) => void;
  setMode: (mode: Mode) => void;
  cycleMode: () => void;
  /** Every theme's remembered mode (decision 78). */
  modes: Record<string, Mode>;
  /** Change the remembered mode of any theme without switching to it. */
  setModeFor: (themeId: string, mode: Mode) => void;
}

const ThemeContext = createContext<ThemeContextValue | null>(null);

function initialTheme(): string {
  return document.documentElement.getAttribute("data-prr-theme") || "raycast";
}

function initialModes(theme: string): Record<string, Mode> {
  const attr = document.documentElement.getAttribute("data-theme");
  return attr === "light" || attr === "dark" ? { [theme]: attr } : {};
}

export function ThemeProvider({
  children,
  save = () => {},
  initialSettings,
}: {
  children?: ReactNode;
  save?: (settings: ThemeSettings) => void;
  initialSettings?: Partial<ThemeSettings>;
}) {
  const [state, setState] = useState<ThemeSettings>(() => {
    const theme = initialSettings?.theme ?? initialTheme();
    return { theme, modes: initialSettings?.modes ?? initialModes(theme) };
  });

  const commit = useCallback(
    (next: ThemeSettings) => {
      setState(next);
      applyTheme(themeHref(next.theme), modeFor(next.modes, next.theme));
      document.documentElement.setAttribute("data-prr-theme", next.theme);
      save(next);
    },
    [save],
  );

  const value = useMemo<ThemeContextValue>(() => {
    const mode = modeFor(state.modes, state.theme);
    const setMode = (m: Mode) => commit({ ...state, modes: { ...state.modes, [state.theme]: m } });
    return {
      theme: state.theme,
      mode,
      setTheme: (id) => commit({ ...state, theme: id }),
      setMode,
      cycleMode: () => setMode(nextMode(mode)),
      modes: state.modes,
      setModeFor: (id, m) => commit({ ...state, modes: { ...state.modes, [id]: m } }),
    };
  }, [state, commit]);

  return createElement(ThemeContext.Provider, { value }, children);
}

export function useTheme(): ThemeContextValue {
  const ctx = useContext(ThemeContext);
  if (!ctx) throw new Error("useTheme must be used inside ThemeProvider");
  return ctx;
}
