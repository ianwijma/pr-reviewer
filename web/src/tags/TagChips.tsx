import type { CSSProperties, ReactNode } from "react";
import type { Label } from "../generated/Label";
import { labelColor, rowChips } from "./model";
import "./tags.css";

/** A local tag: filled accent chip with a # mark. `prr` is the hook of the chip itself. */
export function TagChip({ name, prr, children }: { name: ReactNode; prr: string; children?: ReactNode }) {
  return (
    <span className="chip acc" data-ui="chip" data-tone="accent" data-kind="tag" title="Local tag · stays on this machine" data-prr={prr}>
      <span className="g" aria-hidden="true" data-prr={`${prr}.glyph`}>#</span>
      <span className="tx" data-prr={`${prr}.text`}>{children ?? name}</span>
    </span>
  );
}

/** A native forge label: outlined chip with the forge's own colour dot (raw data from the forge, not a theme token). */
export function LabelChip({ label, prr }: { label: Label; prr: string }) {
  const color = labelColor(label.color);
  return (
    <span className="chip outline" data-ui="chip" data-tone="outline" data-kind="label" title="GitHub label · read-only" data-prr={prr}>
      <i className="dot" data-ui="dot" data-kind="label" style={color ? ({ "--lc": color } as CSSProperties) : undefined} data-prr={`${prr}.dot`} />
      <span className="tx" data-prr={`${prr}.text`}>{label.name}</span>
    </span>
  );
}

/** Chips on an inbox row: tags first, then labels, at most 2 items; with more, one chip and "+N" (hover lists the rest). */
export function RowTags({ tags, labels }: { tags: ReadonlyArray<string>; labels: ReadonlyArray<Label> }) {
  const { shown, more } = rowChips(tags, labels);
  if (shown.length === 0) return null;
  return (
    <span className="tags" data-prr="inbox.list.row.tags">
      {shown.map((c) =>
        c.kind === "tag" ? (
          <TagChip key={`t:${c.name}`} name={c.name} prr="inbox.list.row.tags.tag" />
        ) : (
          <LabelChip key={`l:${c.name}`} label={{ name: c.name, color: c.color }} prr="inbox.list.row.tags.label" />
        ),
      )}
      {more && (
        <span className="chip" data-ui="chip" title={more.title} data-prr="inbox.list.row.tags.more">
          +{more.n}
        </span>
      )}
    </span>
  );
}
