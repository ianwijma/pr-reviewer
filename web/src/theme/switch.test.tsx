import { act, renderHook } from "@testing-library/react";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  ThemeProvider,
  applyTheme,
  builtinThemes,
  keepThemeLast,
  modeFor,
  nextMode,
  themeHref,
  useTheme,
} from "./switch";

beforeEach(() => {
  document.head.querySelectorAll("#prr-theme").forEach((n) => n.remove());
  document.documentElement.removeAttribute("data-theme");
  document.documentElement.setAttribute("data-prr-theme", "raycast");
});

describe("applyTheme", () => {
  it("creates the link, then updates it in place", () => {
    applyTheme("/themes/aqua.css", "light");
    const links = document.querySelectorAll("#prr-theme");
    expect(links).toHaveLength(1);
    expect(links[0]?.getAttribute("href")).toBe("/themes/aqua.css");
    applyTheme("/themes/kde.css", "dark");
    expect(document.querySelectorAll("#prr-theme")).toHaveLength(1);
    expect(document.getElementById("prr-theme")?.getAttribute("href")).toBe("/themes/kde.css");
  });

  it("removes data-theme for system and sets it otherwise", () => {
    applyTheme("/themes/aqua.css", "dark");
    expect(document.documentElement.getAttribute("data-theme")).toBe("dark");
    applyTheme("/themes/aqua.css", "system");
    expect(document.documentElement.hasAttribute("data-theme")).toBe(false);
  });
});

describe("keepThemeLast", () => {
  it("moves the theme link behind later stylesheets", () => {
    applyTheme("/themes/aqua.css", "system");
    const style = document.createElement("style");
    style.id = "late";
    document.head.appendChild(style);
    expect(document.head.lastElementChild?.id).toBe("late");
    keepThemeLast();
    expect(document.head.lastElementChild?.id).toBe("prr-theme");
    style.remove();
  });
});

describe("helpers", () => {
  it("cycles light, dark, system", () => {
    expect(nextMode("light")).toBe("dark");
    expect(nextMode("dark")).toBe("system");
    expect(nextMode("system")).toBe("light");
  });
  it("defaults modeFor to system", () => {
    expect(modeFor({}, "aqua")).toBe("system");
    expect(modeFor(undefined, "aqua")).toBe("system");
    expect(modeFor({ aqua: "dark" }, "aqua")).toBe("dark");
  });
  it("builds hrefs and lists 11 built-ins", () => {
    expect(themeHref("aqua")).toBe("/themes/aqua.css");
    expect(themeHref("user:twitch.css")).toBe("/themes/user/twitch.css");
    expect(builtinThemes).toHaveLength(11);
  });
});

describe("ThemeProvider", () => {
  const wrapper = (save: () => void) =>
    function W({ children }: { children: ReactNode }) {
      return <ThemeProvider save={save}>{children}</ThemeProvider>;
    };

  it("keeps a separate mode per theme", () => {
    const save = vi.fn();
    const { result } = renderHook(() => useTheme(), { wrapper: wrapper(save) });
    expect(result.current.theme).toBe("raycast");
    expect(result.current.mode).toBe("system");

    act(() => result.current.setMode("dark"));
    act(() => result.current.setTheme("aqua"));
    expect(result.current.mode).toBe("system");
    expect(document.documentElement.hasAttribute("data-theme")).toBe(false);

    act(() => result.current.setMode("light"));
    expect(document.documentElement.getAttribute("data-theme")).toBe("light");

    act(() => result.current.setTheme("raycast"));
    expect(result.current.mode).toBe("dark");
    expect(document.documentElement.getAttribute("data-theme")).toBe("dark");
    expect(document.getElementById("prr-theme")?.getAttribute("href")).toBe("/themes/raycast.css");

    act(() => result.current.setTheme("aqua"));
    expect(result.current.mode).toBe("light");
    expect(save).toHaveBeenLastCalledWith({ theme: "aqua", modes: { raycast: "dark", aqua: "light" } });
  });

  it("cycles the mode", () => {
    const { result } = renderHook(() => useTheme(), { wrapper: wrapper(() => {}) });
    act(() => result.current.cycleMode());
    expect(result.current.mode).toBe("light");
    act(() => result.current.cycleMode());
    expect(result.current.mode).toBe("dark");
    act(() => result.current.cycleMode());
    expect(result.current.mode).toBe("system");
  });
});
