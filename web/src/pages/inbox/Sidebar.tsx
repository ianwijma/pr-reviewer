import { Fragment } from "react";
import type { Forge } from "../../generated/Forge";
import type { Section } from "../../generated/Section";
import { ForgeLogo, forgeName } from "./ForgeLogo";
import { SECTIONS } from "./model";

const FORGES: ReadonlyArray<Forge> = ["github", "bitbucket"];

export function Sidebar({
  section,
  setSection,
  counts,
  repos,
  repo,
  setRepo,
}: {
  section: Section;
  setSection: (s: Section) => void;
  counts: Record<Section, number>;
  repos: Array<{ repo: string; count: number; forge: Forge }>;
  repo: string | null;
  setRepo: (r: string | null) => void;
}) {
  return (
    <aside className="side" aria-label="Sections" data-prr="app.sidebar">
      {SECTIONS.map((s, i) => (
        <a
          key={s.id}
          href="#"
          aria-current={section === s.id ? "true" : undefined}
          data-current={section === s.id ? "" : undefined}
          data-prr="app.sidebar.item"
          data-ui="nav-item"
          data-kind="view"
          data-section={s.id}
          onClick={(e) => {
            e.preventDefault();
            setSection(s.id);
          }}
        >
          <span data-prr="app.sidebar.item.label">{s.label}</span>{" "}
          <span className="n" data-prr="app.sidebar.item.count">{counts[s.id]}</span>
          <span className="kbd" data-ui="keycap" data-prr="app.sidebar.item.key">{i + 1}</span>
        </a>
      ))}
      <a href="#" aria-disabled="true" tabIndex={-1} data-disabled="" data-prr="app.sidebar.item" data-ui="nav-item" data-kind="view" onClick={(e) => e.preventDefault()}>
        <span data-prr="app.sidebar.item.label">Saved filters</span>
      </a>
      {FORGES.map((forge) => {
        const list = repos.filter((r) => r.forge === forge);
        return (
          <Fragment key={forge}>
            <h4 data-prr="app.sidebar.heading">{forgeName(forge)}</h4>
            {list.map((r) => (
              <a
                key={r.repo}
                href="#"
                aria-current={repo === r.repo ? "true" : undefined}
                data-current={repo === r.repo ? "" : undefined}
                data-prr="app.sidebar.item"
                data-ui="nav-item"
                data-kind="repo"
                data-forge={forge === "github" ? "gh" : "bb"}
                data-repo={r.repo}
                onClick={(e) => {
                  e.preventDefault();
                  setRepo(repo === r.repo ? null : r.repo);
                }}
              >
                <ForgeLogo forge={forge} prr="app.sidebar.item.forge" />
                <span data-prr="app.sidebar.item.label">{r.repo}</span>{" "}
                <span className="n" data-prr="app.sidebar.item.count">{r.count}</span>
              </a>
            ))}
            {list.length === 0 && forge === "bitbucket" && (
              <a href="#" aria-disabled="true" tabIndex={-1} data-disabled="" data-prr="app.sidebar.item" data-ui="nav-item" data-kind="repo" data-forge="bb" onClick={(e) => e.preventDefault()}>
                <ForgeLogo forge="bitbucket" prr="app.sidebar.item.forge" />
                <span data-prr="app.sidebar.item.label">No repos yet</span>
              </a>
            )}
          </Fragment>
        );
      })}
    </aside>
  );
}
