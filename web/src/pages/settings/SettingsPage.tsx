import { useNavigate } from "@tanstack/react-router";
import { useEffect } from "react";
import { isTypingTarget } from "../../keys/scopes";
import { useUiStore } from "../../keys/ui";
import { AccountsTab } from "./AccountsTab";
import { AiTab } from "./AiTab";
import { AppearanceTab } from "./AppearanceTab";
import { DataTab } from "./DataTab";
import { KeyboardTab } from "./KeyboardTab";
import { LaterTab } from "./LaterTab";
import { PeopleTab } from "./PeopleTab";
import { ReposTab } from "./ReposTab";
import { ReviewTab } from "./ReviewTab";
import { SETTINGS_TABS } from "./tabs";
import "./settings-pages.css";

function Tab({ slug }: { slug: string }) {
  switch (slug) {
    case "accounts":
      return <AccountsTab />;
    case "ai":
      return <AiTab />;
    case "repos":
      return <ReposTab />;
    case "review":
      return <ReviewTab />;
    case "appearance":
      return <AppearanceTab />;
    case "keyboard":
      return <KeyboardTab />;
    case "people":
      return <PeopleTab />;
    case "data":
      return <DataTab />;
    default: {
      const tab = SETTINGS_TABS.find((t) => t.slug === slug);
      return <LaterTab slug={tab?.slug ?? slug} title={tab?.label ?? slug} />;
    }
  }
}

/** Settings: sidebar with the nine tabs (keys 1 to 9) and the tab content. `tab` is the `$tab` route param. */
export function SettingsPage({ tab }: { tab: string }) {
  const navigate = useNavigate();
  const ui = useUiStore();

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || e.altKey || e.shiftKey || e.repeat) return;
      const { paletteOpen, shortcutsOpen } = ui.getState();
      if (paletteOpen || shortcutsOpen || isTypingTarget(e.target)) return;
      const n = Number(e.key);
      const target = Number.isInteger(n) ? SETTINGS_TABS[n - 1] : undefined;
      if (!target) return;
      e.preventDefault();
      void navigate({ to: "/settings/$tab", params: { tab: target.slug } });
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [navigate, ui]);

  return (
    <>
      <aside className="side" aria-label="Settings sections" data-prr="app.sidebar">
        {SETTINGS_TABS.map((t, i) => {
          const current = t.slug === tab;
          return (
            <a
              key={t.slug}
              href={`/settings/${t.slug}`}
              onClick={(e) => {
                e.preventDefault();
                void navigate({ to: "/settings/$tab", params: { tab: t.slug } });
              }}
              aria-current={current ? "true" : undefined}
              data-current={current ? "" : undefined}
              data-ui="nav-item"
              data-kind="section"
              data-prr="app.sidebar.item"
            >
              <span data-prr="app.sidebar.item.label">{t.label}</span>{" "}
              <span className="kbd" data-ui="keycap" data-prr="app.sidebar.item.key">{i + 1}</span>
            </a>
          );
        })}
      </aside>
      <div className="content" data-prr="settings.content" data-tab={tab}>
        <Tab slug={tab} />
      </div>
    </>
  );
}
