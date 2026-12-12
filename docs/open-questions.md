# Open questions

Research: `docs/research/01-existing-products.md`, `02-api-feasibility.md`, `03-open-source-bases.md`, `04-speed-and-quality-methods.md`.

Answered items are in `docs/decisions.md`. Numbers continue from there (next free number: 196).

## Open

None.

## To be confirmed

All M9 (Metrics). Detail in `docs/specs/m9-metrics.md` section 7.

| # | Question | Proposed decision | Why |
| --- | --- | --- | --- |
| 188 | How is "time in review" measured? | Wall clock from my first open of the PR in prr to my verdict. The scatter's speed axis uses focused visible time. | Needs no forge request time; matches the mockup. |
| 189 | What are the start and end of "time to first action"? | From my first open to my first posted comment or verdict. | Same start point as 188; data is already local. |
| 190 | Which PRs count as "reviewed"? | PRs with at least one verdict from me in the period, bulk approvals included. PRs never opened stay out of the time metrics and the scatter. | A bulk approve is a review; it has no time data. |
| 191 | How is a revert or fix-up PR detected? | Later PR in the same repo within 14 days of the merge. Revert: title starts with "Revert" and names the original. Fix-up: links the original and has "fix" in the title. | Simple, no AI; plan 2.10 asks for both. |
| 192 | New storage for metrics? | Migration V10: `detail` column on `metric_event`, new tables `metric_pr` and `metric_followup`. | PR data is cached 7 days only; 30 and 90 day periods need more. |
| 193 | Alarm when over 70 % of findings are dismissed (risk 14)? | A neutral text note on that precision row, no warning colour. | Risk 14 asks for it; the mockup draws none. |
| 194 | Where do "comments per 100 lines" show? | In the "Median depth" tile subtext and the scatter tooltip. | The mockup has no slot for it. |
| 195 | Build the Export menu (CSV, JSON; decision 62) in M9? | No. It is priority L; the button is left out for now. | Keeps M9 to its plan scope. |
