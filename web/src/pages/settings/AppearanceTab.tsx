import { useQueryClient } from "@tanstack/react-query";
import { useMemo } from "react";
import { queryKeys, useThemes } from "../../api/hooks";
import { builtinThemes, themeHref, useTheme, type Mode } from "../../theme/switch";

const MODES: ReadonlyArray<{ mode: Mode; label: string }> = [
  { mode: "light", label: "Light" },
  { mode: "dark", label: "Dark" },
  { mode: "system", label: "System" },
];

/**
 * A small live preview: the app's own stylesheets plus the theme's file, in a frame of its own,
 * so every card shows its theme in its mode without touching the page you are on.
 */
function previewDoc(href: string, mode: Mode): string {
  const sheets = Array.from(document.head.querySelectorAll('link[rel="stylesheet"], style'))
    .filter((el) => el.id !== "prr-theme")
    // The sandboxed frame has an opaque origin: a `crossorigin` stylesheet would need CORS headers and fail.
    .map((el) => el.outerHTML.replace(/\scrossorigin(="[^"]*")?/g, ""))
    .join("");
  const attr = mode === "system" ? "" : ` data-theme="${mode}"`;
  const abs = new URL(href, document.baseURI).href;
  return `<!doctype html><html${attr}><head><meta charset="utf-8">${sheets}<link rel="stylesheet" href="${abs}"></head>
<body data-prr="app.body"><div data-prr="app.backdrop" aria-hidden="true"></div>
<div class="app" data-prr="app.shell" data-screen="inbox">
<header class="topbar" data-prr="app.topbar"><div class="brand" data-prr="app.topbar.brand"><i data-prr="app.topbar.brand.mark"></i><span data-prr="app.topbar.brand.name">prr</span></div>
<nav class="nav" data-prr="app.topbar.nav"><a data-ui="nav-item" data-current data-prr="app.topbar.nav.item">Inbox</a><a data-ui="nav-item" data-prr="app.topbar.nav.item">Bulk</a><a data-ui="nav-item" data-prr="app.topbar.nav.item">Settings</a></nav></header>
<div class="main" data-prr="app.main"><aside class="side" data-prr="app.sidebar"><a data-ui="nav-item" data-kind="section" data-current data-prr="app.sidebar.item">Review requested</a><a data-ui="nav-item" data-kind="section" data-prr="app.sidebar.item">Mine</a></aside>
<div class="content" data-prr="settings.content"><div class="card" data-ui="card" data-prr="preview.card"><div class="ch" data-ui="card-header" data-prr="preview.card.header"><h2 data-prr="preview.card.title">Fix flaky retry</h2><span class="chip low" data-ui="chip" data-tone="low" data-prr="preview.card.chip">CI passing</span></div>
<div class="cb" data-prr="preview.card.body"><span data-text="secondary" data-prr="preview.card.text">acme/api #4412</span><button class="btn sm primary" data-ui="button" data-variant="primary" data-size="sm" data-prr="preview.card.button">Open</button></div></div></div></div></div></body></html>`;
}

export function AppearanceTab() {
  const themes = useThemes();
  const theme = useTheme();
  const qc = useQueryClient();
  const list = useMemo(
    () => themes.data?.themes ?? builtinThemes.map((t) => ({ ...t, builtin: true })),
    [themes.data],
  );
  const folder = themes.data?.userFolder ?? "";

  return (
    <>
      <div className="card wide" data-ui="card" data-prr="settings.appearance.themes">
        <div className="ch" data-ui="card-header" data-prr="settings.appearance.themes.header">
          <h2 data-prr="settings.appearance.themes.header.title">Theme</h2>
          <span className="chip" data-ui="chip" data-prr="settings.appearance.themes.header.count">{list.length}</span>
          <span className="spacer" data-prr="settings.appearance.themes.header.spacer" />
          <span data-text="secondary" style={{ fontSize: 12 }} data-prr="settings.appearance.themes.header.hint">Each theme remembers its own light, dark or system mode.</span>
        </div>
        <div className="cb" data-prr="settings.appearance.themes.body">
          <div className="themes" data-ui="scroll" data-prr="settings.appearance.themes.grid">
            {list.map((t) => {
              const active = t.id === theme.theme;
              const mode: Mode = theme.modes[t.id] ?? "system";
              const p = "settings.appearance.themes.item";
              return (
                <div key={t.id} className="tc" data-ui="theme-card" data-selected={active ? "" : undefined} data-theme-id={t.id} data-prr={p}>
                  <div className="pv" data-ui="theme-swatch" data-prr={`${p}.preview`}>
                    <iframe
                      title={`${t.name} preview`}
                      tabIndex={-1}
                      sandbox=""
                      srcDoc={previewDoc(themeHref(t.id), mode)}
                      data-prr={`${p}.preview.frame`}
                    />
                  </div>
                  <div className="nm" data-prr={`${p}.title`}>
                    <span data-prr={`${p}.name`}>{t.name}</span>
                    <span className="spacer" data-prr={`${p}.spacer`} />
                    <span className="chip outline" data-ui="chip" data-tone="outline" data-prr={`${p}.source`}>{t.builtin ? "Built-in" : "Yours"}</span>
                  </div>
                  <div className="row2" data-prr={`${p}.controls`}>
                    <div className="seg" role="radiogroup" aria-label={`${t.name} mode`} data-ui="segmented" data-prr={`${p}.mode`}>
                      {MODES.map((m) => (
                        <span
                          key={m.mode}
                          role="radio"
                          aria-checked={m.mode === mode}
                          tabIndex={0}
                          className={m.mode === mode ? "on" : undefined}
                          data-selected={m.mode === mode ? "" : undefined}
                          data-ui="segment"
                          onClick={() => theme.setModeFor(t.id, m.mode)}
                          onKeyDown={(e) => {
                            if (e.key === "Enter" || e.key === " ") {
                              e.preventDefault();
                              theme.setModeFor(t.id, m.mode);
                            }
                          }}
                          data-prr={`${p}.mode.option`}
                        >
                          {m.label}
                        </span>
                      ))}
                    </div>
                    <span className="spacer" data-prr={`${p}.spacer`} />
                    {active ? (
                      <span className="chip info" data-ui="chip" data-tone="info" data-prr={`${p}.active`}>In use</span>
                    ) : (
                      <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => theme.setTheme(t.id)} data-prr={`${p}.use`}>Use</button>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      </div>

      <div className="card" data-ui="card" data-prr="settings.appearance.folder">
        <div className="ch" data-ui="card-header" data-prr="settings.appearance.folder.header">
          <h2 data-prr="settings.appearance.folder.header.title">Your themes folder</h2>
        </div>
        <div className="cb" data-prr="settings.appearance.folder.body">
          <div data-text="secondary" style={{ fontSize: 12.5 }} data-prr="settings.appearance.folder.help">
            Drop a <span className="mono" data-prr="settings.appearance.folder.help.code">.css</span> file in this folder and it becomes a theme. The name is the file name.
          </div>
          <div className="path" data-ui="field" data-prr="settings.appearance.folder.path">{folder}</div>
          <div style={{ display: "flex", gap: 6 }} data-prr="settings.appearance.folder.actions">
            <button type="button" className="btn sm soft" data-ui="button" data-variant="soft" data-size="sm" onClick={() => void qc.invalidateQueries({ queryKey: queryKeys.themes })} data-prr="settings.appearance.folder.actions.reload">Reload themes</button>
          </div>
        </div>
      </div>

      <div className="card" data-ui="card" data-prr="settings.appearance.guide">
        <div className="ch" data-ui="card-header" data-prr="settings.appearance.guide.header">
          <h2 data-prr="settings.appearance.guide.header.title">Make your own</h2>
        </div>
        <div className="cb" data-prr="settings.appearance.guide.body">
          <div data-text="secondary" style={{ fontSize: 12.5 }} data-prr="settings.appearance.guide.help">
            Colours, surfaces, radii, shadows and fonts only. Layout never changes. The guide <span className="mono" data-prr="settings.appearance.guide.help.code">docs/designs/THEMING.md</span> lists every token and hook, so an AI assistant can write a theme for you in one go.
          </div>
        </div>
      </div>
    </>
  );
}
