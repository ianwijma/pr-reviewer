import * as Dialog from "@radix-ui/react-dialog";
import { useNavigate } from "@tanstack/react-router";
import { Command } from "cmdk";
import { Fragment, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useInbox, useSync, useThemes } from "../api/hooks";
import type { Section } from "../generated/Section";
import { useUi, useUiStore } from "../keys/ui";
import { displayKeys, shortcutById, shortcuts, type KeyContext } from "../keys/registry";
import { Keycaps } from "../overlay/Keycaps";
import { SETTINGS_TABS } from "../pages/settings/tabs";
import { useTheme, type Mode } from "../theme/switch";
import { fuzzyScore, matchRange } from "./fuzzy";
import "./palette.css";

type Page = "root" | "themes" | "modes";

interface Badge {
  text: string;
  tone?: string;
}

interface Entry {
  id: string;
  group: string;
  label: string;
  icon?: string;
  /** Registry keys, shown as keycaps. */
  keys?: string;
  badges?: Badge[];
  disabled?: boolean;
  forge?: "GH" | "BB";
  ref?: string;
  extra?: string[];
  current?: boolean;
  run: () => void;
}

const SECTION_IDS: Section[] = ["reviewRequested", "changesSinceReview", "mine", "watched", "done", "snoozed"];
/** Registry entries that are not palette actions (the palette itself, Esc, the inbox search focus). */
const NOT_ACTIONS = new Set(["palette.open", "overlay.close", "search.focus"]);
const LATER_ACTIONS = ["inbox.ai-review", "inbox.approve", "inbox.request-changes", "inbox.merge"];
const MODE_LABEL: Record<Mode, string> = { light: "Light", dark: "Dark", system: "Follow system" };
const MODE_ICON: Record<Mode, string> = { light: "☀", dark: "☾", system: "◑" };

function Label({ text, query }: { text: string; query: string }) {
  const r = matchRange(text, query);
  if (!r) return <>{text}</>;
  return (
    <>
      {text.slice(0, r[0])}
      <mark data-ui="match" data-prr="palette.item.match">{text.slice(r[0], r[1])}</mark>
      {text.slice(r[1])}
    </>
  );
}

function PaletteBody() {
  const ui = useUiStore();
  const navigate = useNavigate();
  const sync = useSync();
  const theme = useTheme();
  const inbox = useInbox();
  const themes = useThemes();
  const [page, setPage] = useState<Page>("root");
  const [search, setSearch] = useState("");
  const [selected, setSelected] = useState("");
  const rootRef = useRef<HTMLDivElement>(null);

  // cmdk renders a hidden label and a list sizer that take no props; hook them here.
  useLayoutEffect(() => {
    rootRef.current?.querySelector("[cmdk-label]")?.setAttribute("data-prr", "palette.label");
    rootRef.current?.querySelector("[cmdk-list-sizer]")?.setAttribute("data-prr", "palette.list.sizer");
  }, []);

  const themeList = themes.data?.themes ?? [];
  const currentTheme = themeList.find((t) => t.id === theme.theme);
  const currentName = currentTheme?.name ?? theme.theme;

  const entries = useMemo<Entry[]>(() => {
    const close = () => ui.closePalette();
    const go = (to: string, search?: Record<string, string>) => {
      close();
      void navigate({ to, search } as never);
    };
    const ctx: KeyContext = {
      navigate: (to) => void navigate({ to } as never),
      sync: () => sync.mutate(),
      cycleMode: theme.cycleMode,
      focusSearch: () => false,
      ui,
    };
    const out: Entry[] = [];

    if (page === "themes") {
      for (const t of themeList) {
        out.push({
          id: `theme:${t.id}`,
          group: "Switch theme",
          label: `Theme: ${t.name}`,
          icon: "◐",
          badges: [
            t.builtin ? { text: "Built-in" } : { text: "Yours", tone: "outline" },
            ...(t.id === theme.theme ? [{ text: "In use", tone: "info" }] : []),
          ],
          extra: [t.name],
          current: t.id === theme.theme,
          run: () => {
            theme.setTheme(t.id);
            close();
          },
        });
      }
      return out;
    }

    if (page === "modes") {
      for (const m of ["light", "dark", "system"] as const) {
        out.push({
          id: `mode:${m}`,
          group: `Mode for ${currentName}`,
          label: `Theme mode: ${MODE_LABEL[m]}`,
          icon: MODE_ICON[m],
          badges: m === theme.mode ? [{ text: "Now", tone: "low" }] : [],
          extra: [MODE_LABEL[m]],
          run: () => {
            theme.setMode(m);
            close();
          },
        });
      }
      return out;
    }

    for (const s of shortcuts) {
      if (s.scope !== "global" || !s.run || NOT_ACTIONS.has(s.id)) continue;
      const isNav = s.id.startsWith("nav.");
      out.push({
        id: `action:${s.id}`,
        group: "Actions",
        label: s.label,
        icon: isNav ? "⌂" : s.id === "sync.refresh" ? "⟲" : s.id === "theme.cycle" ? "◐" : "▸",
        keys: s.keys,
        run: () => {
          close();
          s.run?.(ctx);
        },
      });
    }
    out.push(
      { id: "action:themes", group: "Actions", label: "Switch theme…", icon: "◐", extra: ["theme"], run: () => { setPage("themes"); setSearch(""); } },
      { id: "action:modes", group: "Actions", label: "Theme mode…", icon: "◑", extra: ["light dark system theme"], run: () => { setPage("modes"); setSearch(""); } },
    );
    for (const id of LATER_ACTIONS) {
      const s = shortcutById(id);
      if (s) out.push({ id: `later:${id}`, group: "Actions", label: `${s.label}…`, icon: "✦", keys: s.keys, badges: [{ text: "later" }], disabled: true, run: () => {} });
    }
    out.push({ id: "later:submit", group: "Actions", label: "Submit review…", icon: "▸", badges: [{ text: "later" }], disabled: true, run: () => {} });

    for (const pr of inbox.data?.prs ?? []) {
      out.push({
        id: `pr:${pr.prKey}`,
        group: "Pull requests",
        label: pr.title,
        forge: pr.ref.forge === "bitbucket" ? "BB" : "GH",
        ref: `${pr.repo} #${pr.ref.number}`,
        extra: [`#${pr.ref.number}`, pr.repo, `${pr.repo}#${pr.ref.number}`, pr.author.login],
        run: () => go("/inbox", { focus: pr.prKey }),
      });
    }
    for (const repo of Object.keys(inbox.data?.repoCounts ?? {}).sort()) {
      out.push({ id: `repo:${repo}`, group: "Repos", label: `Repo: ${repo}`, icon: "▤", extra: [repo], run: () => go("/inbox", { repo }) });
    }
    SECTION_IDS.forEach((section, i) => {
      const s = shortcutById(`inbox.section.${i + 1}`);
      out.push({
        id: `section:${section}`,
        group: "Sections",
        label: s?.label ?? `Section ${i + 1}`,
        icon: "⌂",
        keys: s?.keys,
        run: () => go("/inbox", { section }),
      });
    });
    SETTINGS_TABS.forEach((tab, i) => {
      out.push({
        id: `settings:${tab.slug}`,
        group: "Go to",
        label: `Settings: ${tab.label}`,
        icon: "⚙",
        keys: `g s ${i + 1}`,
        run: () => go(`/settings/${tab.slug}`),
      });
    });
    return out;
  }, [page, themeList, currentName, theme, inbox.data, navigate, sync, ui]);

  const visible = useMemo(() => {
    const scored = entries
      .map((e, order) => ({ e, order, score: fuzzyScore(search, [e.label, ...(e.extra ?? []), e.ref ?? ""]) }))
      .filter((x) => x.score > 0);
    if (search.trim()) scored.sort((a, b) => b.score - a.score || a.order - b.order);
    const groups: Array<{ name: string; items: Entry[] }> = [];
    let prCount = 0;
    for (const { e } of scored) {
      // PRs and repos can number in the thousands: show a few until the user types.
      if (e.group === "Pull requests" && ++prCount > (search.trim() ? 30 : 5)) continue;
      let g = groups.find((x) => x.name === e.group);
      if (!g) groups.push((g = { name: e.group, items: [] }));
      g.items.push(e);
    }
    return groups;
  }, [entries, search]);

  const firstId = visible[0]?.items[0]?.id ?? "";
  const placeholder = page === "themes" ? "Switch theme…" : page === "modes" ? `Mode for ${currentName}…` : "Type a command, PR, repo…";
  const cur = selected && visible.some((g) => g.items.some((e) => e.id === selected)) ? selected : firstId;
  const modeText = MODE_LABEL[theme.mode].toLowerCase();

  return (
    <Command
      ref={rootRef}
      shouldFilter={false}
      label="Command palette"
      value={cur}
      onValueChange={setSelected}
      loop
      onKeyDown={(e) => {
        if (e.key === "Backspace" && !search && page !== "root") {
          e.preventDefault();
          setPage("root");
        }
      }}
      data-prr="palette.command"
    >
      <div className="pin" data-ui="dialog-header" data-prr="palette.input">
        <span data-text="tertiary" data-prr="palette.input.shortcut">{displayKeys(shortcutById("palette.open")?.keys ?? "")}</span>
        <Command.Input
          className="q"
          autoFocus
          value={search}
          onValueChange={setSearch}
          placeholder={placeholder}
          data-prr="palette.input.query"
        />
        <span className="kbd" data-ui="keycap" data-prr="palette.input.close-key">Esc</span>
      </div>
      {page !== "root" && (
        <div className="ctxrow" data-ui="dialog-subbar" data-prr="palette.context">
          Active: <span className="chip acc" data-ui="chip" data-tone="accent" data-prr="palette.context.badge">{currentName} · {modeText}</span>
          {" "}themes come from the built-in list and your themes folder
        </div>
      )}
      <Command.List className="list" data-prr="palette.list">
        {visible.map((g) => (
          <Fragment key={g.name}>
            <div className="gl" data-prr="palette.group-title">{g.name}</div>
            {g.items.map((e, i) => (
              <Command.Item
                key={e.id}
                value={e.id}
                disabled={e.disabled}
                onSelect={e.run}
                className="it"
                data-ui="palette-item"
                data-current={e.id === cur ? "" : undefined}
                data-alt={i % 2 === 1 ? "" : undefined}
                data-prr="palette.item"
              >
                {e.forge ? (
                  <span className={`forge ${e.forge === "GH" ? "gh" : "bb"}`} data-ui="forge" data-forge={e.forge.toLowerCase()} data-prr="palette.item.forge">{e.forge}</span>
                ) : (
                  <span className="ic" data-prr="palette.item.icon">{e.icon}</span>
                )}
                <span data-prr="palette.item.label"><Label text={e.label} query={search} /></span>
                {e.badges?.map((b) => (
                  <span key={b.text} className={`chip${b.tone ? ` ${b.tone}` : ""}`} data-ui="chip" data-tone={b.tone} style={{ height: 17 }} data-prr="palette.item.badge">{b.text}</span>
                ))}
                {e.keys && (
                  <span className="keys" data-prr="palette.item.keys"><Keycaps keys={e.keys} prefix="palette.item" /></span>
                )}
                {e.ref && <span className="mono ref" data-text="tertiary" data-prr="palette.item.ref">{e.ref}</span>}
              </Command.Item>
            ))}
          </Fragment>
        ))}
        <Command.Empty className="empty" data-text="secondary" data-prr="palette.empty">No matches</Command.Empty>
      </Command.List>
      <div className="pfoot" data-ui="dialog-footer" data-prr="palette.footer">
        <span data-prr="palette.footer.item">
          <span className="kbd" data-ui="keycap" data-prr="palette.footer.item.key">↑</span>
          <span className="kbd" data-ui="keycap" data-prr="palette.footer.item.key">↓</span>
          <span data-prr="palette.footer.item.label"> move</span>
        </span>
        <span data-prr="palette.footer.item">
          <span className="kbd" data-ui="keycap" data-prr="palette.footer.item.key">⏎</span>
          <span data-prr="palette.footer.item.label">{page === "root" ? " run" : " apply"}</span>
        </span>
        <span style={{ marginLeft: "auto" }} data-prr="palette.footer.close">
          <span className="kbd" data-ui="keycap" data-prr="palette.footer.close.key">Esc</span>
          <span data-prr="palette.footer.close.label">{page === "root" ? " close · ⌘ is Ctrl on Linux and Windows" : " close · ⌫ back · the choice is remembered"}</span>
        </span>
      </div>
    </Command>
  );
}

/** Command palette (decision 26: its own overlay, not the shortcut overview). Opens with Mod+K. */
export function Palette() {
  const ui = useUiStore();
  const { paletteOpen } = useUi();
  return (
    <Dialog.Root open={paletteOpen} onOpenChange={(o) => (o ? ui.openPalette() : ui.closePalette())}>
      <Dialog.Portal>
        <Dialog.Overlay className="scrim" data-ui="scrim" data-prr="palette.scrim" />
        <div className="stage" data-prr="palette.stage">
          <Dialog.Content
            className="modal pal"
            data-ui="dialog"
            aria-describedby={undefined}
            data-prr="palette.dialog"
          >
            <Dialog.Title className="sr-only" data-prr="palette.title">Command palette</Dialog.Title>
            <PaletteBody />
          </Dialog.Content>
        </div>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
