import { useCallback, useRef, type ReactNode } from "react";
import { useAppState, useSaveSettings } from "../api/hooks";
import type { Settings } from "../generated/Settings";
import { ThemeProvider, type Mode, type ThemeSettings } from "../theme/switch";

/**
 * Wires ThemeProvider to server settings: starts from the saved theme and per-theme modes
 * (decision 78) and saves every change with PUT /api/settings. Renders nothing until the
 * first answer of GET /api/state (the server already painted the right theme).
 */
export function ThemeBridge({ children }: { children?: ReactNode }) {
  const state = useAppState();
  const { mutate } = useSaveSettings();
  const current = useRef<Settings | undefined>(undefined);
  current.current = state.data?.settings;

  const save = useCallback(
    (t: ThemeSettings) => {
      // `ai` comes with the loaded settings; without it the server keeps the stored AI settings.
      mutate({
        sort: "newestActivity",
        diffLayout: "unified",
        diffContinuous: false,
        hideNoise: true,
        hideWhitespace: false,
        ...current.current,
        theme: t.theme,
        modes: t.modes,
      } as Settings);
    },
    [mutate],
  );

  if (state.isPending) return null;
  const s = state.data?.settings;
  return (
    <ThemeProvider
      save={save}
      initialSettings={s ? { theme: s.theme, modes: s.modes as Record<string, Mode> } : undefined}
    >
      {children}
    </ThemeProvider>
  );
}
