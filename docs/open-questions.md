# Open questions

Research: `docs/research/01-existing-products.md`, `02-api-feasibility.md`, `03-open-source-bases.md`, `04-speed-and-quality-methods.md`.

Answered items are in `docs/decisions.md`. Numbers continue from there (next free number: 68).

## Open

None.

## To be confirmed

Proposed by the lead after M0 (`docs/spikes/`). Not decided until Ian confirms; nobody builds on these yet.

| # | Question | Proposed decision | Reason |
| --- | --- | --- | --- |
| 67 | GitHub merge needs the token permission "Contents: write", which also lets the token push code. Ask for it by default? (Needed from M3.) | No. The connect screen asks for it only as an optional extra "for merging". Without it, merge is disabled with an explanation. | Least privilege; review works without it. |
