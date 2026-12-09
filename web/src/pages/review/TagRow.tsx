import { useRef, useState } from "react";
import type { PrDetail } from "../../generated/PrDetail";
import { useKeyHandlers } from "../../keys/KeysProvider";
import { LabelChip, TagChip } from "../../tags/TagChips";
import { TagPopover } from "../../tags/TagPopover";

/** The header's tag row (decision 101): local tags, "+ Tag" and, on GitHub, the native labels. `l` opens the popover on every tab. */
export function TagRow({ detail, prKey }: { detail: PrDetail; prKey: string }) {
  const [open, setOpen] = useState(false);
  const add = useRef<HTMLButtonElement>(null);
  useKeyHandlers({ "review.tag": () => setOpen(true) });
  const s = detail.summary;
  const labels = s.ref.forge === "github" ? s.labels : [];
  return (
    <div className="l3" data-prr="review.header.tag-row">
      <span className="k" data-text="secondary" data-prr="review.header.tag-row.label">Tags</span>
      {detail.localTags.map((t) => (
        <TagChip key={t} name={t} prr="review.header.tag-row.tag" />
      ))}
      <button
        ref={add}
        type="button"
        className="btn sm ghost"
        data-ui="button"
        data-variant="ghost"
        data-size="sm"
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => setOpen(true)}
        data-prr="review.header.tag-row.add"
      >
        + Tag <span className="kbd" data-ui="keycap" data-prr="review.header.tag-row.add.key">l</span>
      </button>
      {labels.length > 0 && (
        <>
          <span className="sep" aria-hidden="true" data-prr="review.header.tag-row.sep" />
          <span className="k" data-text="secondary" data-prr="review.header.tag-row.label">GitHub labels</span>
          {labels.map((l) => (
            <LabelChip key={l.name} label={l} prr="review.header.tag-row.label-chip" />
          ))}
        </>
      )}
      <TagPopover
        open={open}
        onOpenChange={setOpen}
        anchor={add}
        targets={[{ prKey, ref: `${s.repo} #${s.ref.number}`, forge: s.ref.forge, tags: detail.localTags, labels: s.labels }]}
      />
    </div>
  );
}
