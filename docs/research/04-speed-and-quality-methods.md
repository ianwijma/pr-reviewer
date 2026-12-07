# 04 - Methods to review faster without losing quality

Date: 2026-12-07. Track: methods and ideas (tool/UI researched separately).
Method: web search + fetch of key pages. Evidence grades: **A** = peer-reviewed or large-scale independent measurement; **B** = company-reported data (own engineering blog/paper, may be biased); **C** = vendor marketing, survey, or single small study; **D** = opinion / no solid evidence.
Numbers marked `[unverified]` were seen only second-hand in search summaries and not checked in the primary source.

---

## 1. Verdict (top 10, best gain for effort)

| # | Idea | Why |
|---|------|-----|
| 1 | **Measure first: P75 time-in-review + a depth guardrail** (Meta model) | Cheap, and it is the base for every other claim. Speed metric alone invites rubber-stamping. |
| 2 | **"Next reviewable item" queue + keyboard flow** | Meta: +17% daily review actions from queueing the next diff. Pure UI/ordering work. |
| 3 | **Nudges on stale PRs** (who is likely to act, ping them) | Microsoft Nudge: -60% on overdue PRs (randomized); Meta NudgeBot: -7% time in review. Low effort. |
| 4 | **Pre-review automation gate** (CI, lint, tests, security scan green before a human sees it) | Removes machine-judgeable work. Strong consensus, little hard quantification. |
| 5 | **AI first pass + PR summary/intent, but human keeps the severity call** | Atlassian: -30.8% median cycle time (peer-reviewed). Caveat: anchoring risk, no gain on high-severity finds in the one controlled study. |
| 6 | **Noise hiding + semantic diff** (generated files, renames, formatting, moved code) | Low risk, direct cut to lines to read. Evidence is mostly logic/perception, not measured. |
| 7 | **Risk-tiered routing** (low risk: auto/light review; high risk: deep + 2 reviewers) | Meta RADAR and Vercel report big auto-merge shares with *better* revert rates. Highest ceiling, but needs the guardrails in section 6. Start with "light" not "none". |
| 8 | **Group by logical concern + guided order** (not alphabetical) | Survey (1,355 devs) says alphabetical order hurts; decomposition experiment shows fewer false positives. Defect-detection gain unproven. |
| 9 | **Interdiff / "changes since my last review"** | Avoids re-reading; universal reviewer pain. Evidence C/D but near-zero risk. |
| 10 | **Bulk review: cluster similar PRs, review the pattern once** | Dependabot/codemod/AI-batch PRs. No studies; logical gain is large, and risk is controllable by sampling. |

Not recommended early: full auto-approve of AI-authored feature code; relying on AI review alone.

---

## 2. What slows review down and what misses bugs

| Factor | Evidence | Grade |
|---|---|---|
| **PR size.** Google: median change ~24 lines, most under 10 files, one reviewer, first response often within an hour, median approval under 4 h `[figures from student summary of the paper, unverified]`. Google SWE book: "small" ~ up to ~200 lines. | Sadowski et al., ICSE-SEIP 2018 (9M reviews) | A |
| **Review volume vs. yield.** Cisco/SmartBear: <200 LOC ideal, 400 max; defect detection falls after ~60 min; inspection faster than ~450 LOC/h had below-average defect density. | SmartBear marketing summaries of Cisco study (2,500 reviews). Thresholds vary between versions; the "70-90% of defects" claim is marketing. | B/C |
| **Waiting time (first response).** Atlassian: 26% of total PR cycle time is waiting for the first review comment, avg 18 h. Meta: slowest 25% of diffs (P75) drive dissatisfaction, not the median. | Atlassian blog; Meta eng blog 2022 | B |
| **Context switching / staleness.** Meta blog states slow reviews leave code stale and force author context switches. No numbers given. | Meta eng blog | D (stated, not quantified) |
| **Comment count drives author effort.** Google: active author time to address comments grows almost linearly with comment count. | Google research (ML comment resolution) | A/B |
| **Tangled changes.** Controlled experiment: untangled changes gave fewer false positives, no net time difference. Participants were not core devs. | arXiv 1805.10978 | A (small) |
| **File order.** Survey of 1,355 devs: only 10.2% think alphabetical is optimal; 66% want dependency-aware or custom order. IntelliJ study (51,566 reviews): file position affects what gets reviewed. | ICSE 2026 paper; arXiv 2306.06956 | C / B |
| **Fatigue / decision fatigue.** Hypothesis that fatigue makes reviewers skip short, large, or complex changes. Authors say more data needed. | arXiv 2407.01407 | C |
| **AI volume.** AI co-authored PRs: 10.83 issues vs 6.45 for human (1.7x), 470 OSS PRs, by a vendor of AI review. DORA 2025: AI now raises throughput but is still associated with *lower stability*. Microsoft: share of PRs with at least one human review fell 89% -> 68% as AI-authored PRs grew `[secondary coverage]`. | CodeRabbit report; DORA 2025 | C / A (survey-based) |
| **Unclear intent.** Widely claimed (reviewers cannot judge "is this the right change"). I found **no quantified study** isolating it. | | D |

Take-away: the lever is *waiting time and size*, not reading speed. Reading faster is the one thing the evidence says not to push (Cisco rate finding).

---

## 3. Process methods

| Method | What is known | Grade |
|---|---|---|
| Small / stacked PRs | Google culture of small changes (above). I found **no controlled study** of stacked PRs themselves (search returned nothing on Graphite or similar). Plausible via size mechanism. | A for size, D for stacking |
| Review SLAs, nudges | Microsoft Nudge: randomized, 147 repos, 8,500 PRs, -60% completion time for nudged overdue PRs vs. un-nudged; 73% of notifications rated positive (TOSEM 2023). Meta NudgeBot: -6.8% time in review, -9.9% time to first action (FSE 2022, distinguished paper); blog: -7% avg, -12% PRs waiting >3 days. Modelling review duration directly was not accurate; thresholds worked instead. | A |
| Queues / "next reviewable" | Meta: ML-ordered next diff -> +17% daily review actions; users did 44% more actions than average. | B |
| Reviewer recommendation / CODEOWNERS routing | Meta rebuilt recommender: +1.5% diffs reviewed within 24 h, top-3 accuracy 60% -> ~75%. Earlier RevRec: no significant cycle-time change. Small effects; value is mostly correct-owner routing, not speed. | B |
| Risk-based triage / auto-approve | Meta RADAR (arXiv 2605.30208, May 2026): 535K diffs reviewed, 331K landed, 25K/day; revert rate 1/3 and production-incident rate 1/50 of non-RADAR diffs; median wall time -35%. Gates: Diff Risk Score percentile (<=25th to 50th depending on source), AI reviewer confidence >=8/10, no risk signals, SOX/open source never eligible. Selection bias is large (low-risk diffs are safer anyway), so "better revert rate" does not prove review was unnecessary. Vercel reports 58% of PRs in its largest monorepo merge without human review `[could not fetch article; headline only]`. | B (self-reported) |
| Merge queues | Protect main from semantic conflicts; improves stability, not review speed. No review-speed evidence found. | D for this goal |
| Author self-review checklists, PR templates | Common advice; **no solid quantified evidence found**. Cheap and likely helps intent clarity. | D |
| Pre-review automation | Consensus practice (Google/Meta run analyzers before humans). Google's SWE book says reviewers should not spend time on what tools can check. No quantified isolated effect found. | C |

---

## 4. AI methods

| Method | What is known | Grade |
|---|---|---|
| AI first-pass review | Atlassian RovoDev (ICSE 2026, 1,900+ repos, 54K comments): -30.8% median PR cycle time, -35.6% human-written comments. AI comment resolution rate 38.7% vs 44.5% for human comments (so ~87% as actionable). Atlassian blog claims -45% cycle time (own, non-comparable). Microsoft internal reviewer: 600K PRs/month, 90%+ coverage, 10-20% median completion-time gain "early experiments". | A / B |
| False positives | No independent, rigorous rate exists. Reported: up to ~24.8% of correct code blocks drew wrong suggestions in a GPT-4o/Gemini evaluation, doubled without a problem description `[second-hand]`; only 11-16% of tool-flagged issues became customer tickets in 30 days `[unverified origin]`. Rule of thumb from static analysis (Coverity): >30% false positives and people ignore the tool. | C |
| Over-trust / anchoring | Only direct experiment: 29 pros, arXiv 2411.11401. Reviewers kept 89% of LLM-found issues, focused on LLM-pointed locations, found more *minor* issues but **no more high-severity issues**, no time saved. Related: telling an LLM reviewer the change is "bug-free" cut its detection 16-93% (arXiv 2603.18740), so do not feed the AI the author's confidence. Surveys (Qodo, via The Register) suggest many devs *under*-trust and re-review anyway. | B (small n) |
| Which comments get acted on | arXiv 2510.05450: readability, bug, maintainability comments resolved more than design comments. AI is better at local issues than design. | B |
| PR summaries / walkthroughs | Widely shipped (Copilot, CodeRabbit etc.). I found **no controlled measure** of reviewer speed or accuracy from summaries alone. Risk: summary describes what the code does, not what it was meant to do. | D |
| Intent-vs-diff check (link issue/spec, ask "does diff do only this?") | Logical, used by vendors. **No evidence found.** Good fit for AI-authored PRs where the prompt/spec exists. | D |
| Risk scoring | Meta Diff Risk Score (predicts SEV likelihood; Meta eng blog Aug 2025, arXiv 2410.06351). Real production use. Needs training data; a lightweight heuristic (size, files touched, sensitive paths, test delta, author history) is the practical start. | B |
| Auto-fix of findings | Google ML-suggested edits for review comments; UI change raised previews from 20% to 30%. Fits "AI proposes patch, human accepts". | B |
| Multi-agent / verified review | Benchmarks of code-review agents on bug detection exist (e.g. arXiv 2610.13668) but I did not read results. Design principle with support in the framing-bias result: a verifier pass that must produce a reproducing test or evidence before a finding is shown should cut false positives. **Unproven for review; mark as hypothesis.** | D |

---

## 5. Visual and UI methods

Little of this has controlled evidence; most is design logic plus vendor adoption. Rated on cost to build and risk.

| Method | Evidence / reasoning | Grade |
|---|---|---|
| Hide noise: generated files, lockfiles, renames, whitespace, moved code | Directly cuts lines to read; Cisco finding says volume matters. Not measured on its own. Must stay one click from visible (a bug can hide in "generated"). | D (logic) |
| Semantic / structural diff (AST based, e.g. difftastic-style) | Fewer false-changed lines on formatting/moves. No review-outcome study found. | D |
| Change ordering as guided tour (dependency/data-flow, tests last or first) | Survey 66% want it; IntelliJ order study shows order changes outcomes; decomposition experiment: fewer false positives. No proven defect-detection gain. | C |
| Group by logical concern | As above; also needs AI or commit structure. | C |
| Dependency / impact graph | Helps "what else does this touch". No evidence found. | D |
| Before/after screenshots, preview deployments, visual regression | Makes UI changes judgeable without checkout; fits the user's own "show visuals" preference. No review study. | D |
| Test-evidence panel (what tests ran, coverage of changed lines, new tests present) | Lets reviewer verify instead of infer; ties to risk score. No study. | D |
| Keyboard-driven flow, inbox-zero triage, batch actions | Meta "next diff" result (+17%) is the nearest evidence for queue flow. Rest is UX practice. | B (queue) / D |
| Interdiff / "changes since my last review", resolved-thread tracking | Standard in Gerrit/Phabricator; reviewers re-read less. No quantified study found. | D |

---

## 6. Bulk review ideas (many PRs, mostly AI-written)

All evidence level D (no studies found); reasoning only. Test them with the metrics in section 7.

- **Cluster similar PRs** (same bot, same codemod, same file pattern, same title shape, near-identical diff hash). Review one representative in full.
- **Review the pattern once, apply to all**: a decision on the representative is propagated; each clone still passes an *automatic equivalence check* (diff is structurally the same modulo names/paths). Anything that deviates drops out of the cluster into normal review. This is the key safety property.
- **Sampling**: for clusters that pass equivalence, human-open a random sample (e.g. 10% or at least 2) plus every one that touches a sensitive path. Use higher rates for new patterns, lower once a pattern has a clean record.
- **Dependabot-style** updates: auto-merge patch bumps when CI + changelog diff is clean; human for majors. Common practice, evidence anecdotal.
- **Batch-review AI agent output**: ask the author-agent to split into stacked PRs by concern and to attach a spec/intent block; cluster across the agent's PRs.

---

## 7. Metrics to prove quality did not drop

| Metric | Role | Notes |
|---|---|---|
| P75 time in review (Meta) | Speed goal | P75, not median: tail drives satisfaction. |
| Time to first review / pickup time | Speed | LinearB 2026 elite: <1 h pickup (P75), review time <3 h (P75), from 8.1M PRs of its customers. Vendor-sourced benchmark. |
| Time to merge / cycle time | Speed | Watch for gaming by splitting PRs. |
| Eyeball time / review depth (time viewing the diff, files opened, comments per 100 lines, % PRs approved with no comment and <N seconds) | Quality guardrail | Meta uses eyeball time specifically to detect rubber-stamping. |
| Escaped defects (bugs traced to a merged PR, found after merge) | Quality | The real outcome; slow to measure. Track per risk tier. |
| Revert / hotfix rate within 7-14 days | Quality | Cheap proxy. Meta compares RADAR vs non-RADAR. Beware selection bias; compare within the same risk tier. |
| Change failure rate, incident rate (DORA) | Quality | DORA 2025 shows AI raises throughput with stability risk, so keep this on the dashboard. |
| AI finding precision: accepted/dismissed ratio, resolved-comment rate | AI quality | Atlassian reference: 38.7%. If dismissal climbs, reviewers will start ignoring it. |
| Auto-approve audit: sampled post-hoc human review of auto-approved PRs | Safety net for triage | Measure the miss rate directly. |
| Anchoring check: seeded-bug test (plant known bugs in a sample, see if they are caught with/without AI) | Over-trust | My suggestion; no published protocol. |

---

## 8. Ranked table of ideas

Gain / effort / quality-risk: L = low, M = medium, H = high. Evidence: A-D as defined at top.

| Rank | Idea | Expected gain | Effort | Risk to quality | Evidence |
|---|---|---|---|---|---|
| 1 | Track P75 time-in-review + eyeball/depth guardrail | M (enables all) | L | L | B |
| 2 | Stale-PR nudges to likely reviewer | M-H (up to -60% on overdue ones) | L | L | A |
| 3 | "Next item" queue, keyboard-first, inbox triage | M (+17% review actions) | M | L | B |
| 4 | Pre-review automation gate (CI/lint/tests/security must be green; show results) | M | L | L | C |
| 5 | AI first-pass review as *advisory*, ranked by severity, with evidence | M-H (-30% cycle time) | M | M (anchoring) | A/B |
| 6 | Noise hiding with one-click reveal | M | L | L | D |
| 7 | Risk score (heuristic first) -> tiered review depth | H | M | M | B |
| 8 | Auto/light-approve lowest tier with audit sampling | H | M | M-H | B |
| 9 | Group by concern + guided order | M | M-H | L | C |
| 10 | Interdiff / changes since my last review | M | M | L | D |
| 11 | PR summary + intent-vs-diff check against linked spec | M | M | M (summary can mislead) | D |
| 12 | Clustering of similar PRs, review once, equivalence check | H for bulk | M-H | M | D |
| 13 | Sampling policy for clusters | M-H | L | M | D |
| 14 | Semantic/structural diff | M | M | L | D |
| 15 | Preview/screenshot evidence for UI PRs | M (UI PRs) | M | L | D |
| 16 | Test-evidence panel | M | M | L | D |
| 17 | AI auto-fix suggestions for findings | M | M | L-M | B |
| 18 | Multi-agent verified review (finding must carry reproduction/evidence) | M (fewer false positives) | H | L | D |
| 19 | Small/stacked PR policy for authors (esp. agents) | H | M (policy) | L | A (size), D (stack) |
| 20 | Author checklist + PR template with intent field | L-M | L | L | D |
| 21 | CODEOWNERS / reviewer recommendation | L-M | L | L | B |
| 22 | Merge queue | L for speed | M | L | D |
| 23 | Dependency/impact graph | L-M | H | L | D |

---

## 9. Caveats

- Most hard numbers come from companies reporting on themselves (Meta, Atlassian, Microsoft, Vercel) or vendors (CodeRabbit, LinearB, SmartBear). Independent replication is rare.
- Cisco/SmartBear numbers circulate as marketing; thresholds differ between copies. Use as direction only.
- Meta RADAR "revert rate 1/3" is the arXiv text; one explainer said 1/13. Re-check before quoting. Selection bias applies.
- Several arXiv IDs came from search results dated 2026 and I only saw abstracts/snippets: 2605.30208, 2601.01129, 2603.18740, 2610.13668, 2611.18939, 2605.17548. Verify before citing in a document.
- I could not fetch the Meta time-in-review page for DORA's PR-size content; DORA 2025 PR-size figures were not found, so nothing is attributed to DORA on size.
- No evidence found for: author checklists, PR templates, merge queues for speed, summaries' effect on speed, intent checks, stacked PRs, clustering/bulk methods.

## 10. Sources

- Google, Modern Code Review: A Case Study at Google: https://research.google/pubs/modern-code-review-a-case-study-at-google/
- Google, Resolving Code Review Comments with ML: https://research.google/pubs/resolving-code-review-comments-with-machine-learning/
- DX summary, Reducing code review time at Google: https://newsletter.getdx.com/p/reducing-code-review-time-at-google
- SmartBear, what is code review: https://smartbear.com/learn/code-review/what-is-code-review/
- Meta, Time In Review: https://engineering.fb.com/2022/11/16/culture/meta-code-review-time-improving/
- Meta, Using Nudges to Accelerate Code Reviews at Scale (FSE 2022): https://2022.esec-fse.org/details/fse-2022-research-papers/26/Using-Nudges-to-Accelerate-Code-Reviews-at-Scale
- Meta, Diff Risk Score: https://engineering.fb.com/2025/08/06/developer-tools/diff-risk-score-drs-ai-risk-aware-software-development-meta/
- Meta, Moving Faster and Reducing Risk (DRS paper): https://arxiv.org/abs/2410.06351
- Meta, RADAR: https://arxiv.org/abs/2605.30208
- Microsoft, Nudge (TOSEM): https://arxiv.org/abs/2011.12468
- Microsoft, AI-powered code reviews at scale: https://devblogs.microsoft.com/engineering-at-microsoft/enhancing-code-quality-at-scale-with-ai-powered-code-reviews/
- Microsoft coding agents / 24% merged PRs (coverage): https://www.techrepublic.com/article/news-ai-coding-agents-microsoft-pull-requests/
- Atlassian RovoDev Code Reviewer: https://arxiv.org/abs/2601.01129
- Atlassian blog, cut PR cycle time: https://www.atlassian.com/blog/rovo/how-we-cut-pr-cycle-time-with-ai-code-reviews
- Human + LLM review anchoring experiment: https://arxiv.org/abs/2411.11401
- Framing bias in LLM reviewers: https://arxiv.org/abs/2603.18740
- Which review comments get resolved: https://arxiv.org/abs/2510.05450
- Change decomposition experiment: https://arxiv.org/abs/1805.10978
- File ordering (ICSE 2026): https://conf.researchr.org/details/icse-2026/icse-2026-research-track/310/Breaking-the-Alphabet-Rethinking-File-Ordering-in-Code-Review
- File ordering, IntelliJ study: https://arxiv.org/abs/2306.06956
- Debiasing code review (fatigue hypothesis): https://arxiv.org/abs/2407.01407
- DORA 2025 AI report: https://services.google.com/fh/files/misc/2025_state_of_ai_assisted_software_development.pdf
- DORA 2025 summary: https://dora.dev/insights/dora-2025-year-in-review/
- CodeRabbit AI vs human report: https://www.coderabbit.ai/blog/state-of-AI-vs-human-code-generation-report
- LinearB 2026 benchmarks: https://assets.linearb.io/image/upload/v1765300694/resources/LinearB_2026_Software_Engineering_Benchmarks_Report.pdf
- Vercel, 58% of PRs merge without human review (fetch failed): https://vercel.com/blog/58-percent-of-prs-in-our-largest-monorepo-merge-without-human-review
- Agentic code review vision paper: https://arxiv.org/abs/2605.17548
- GitHub, 60 million Copilot code reviews: https://github.blog/news-insights/company-news/60-million-copilot-code-reviews-and-counting/
