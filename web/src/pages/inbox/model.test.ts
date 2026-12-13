import { describe, expect, it } from "vitest";
import {
  NO_FILTERS,
  applyLocal,
  clusterBadge,
  filterPrs,
  groupByCluster,
  isStale,
  nextReviewable,
  pickInitialSection,
  pruneSelection,
  rangeKeys,
  repoCounts,
  tagCalls,
  sectionCounts,
  shortAge,
  snoozeChoices,
  sortPrs,
  visiblePrs,
} from "./model";
import { DAY_MS, HOUR, makePr, NOW } from "./testkit";

const ago = (ms: number) => new Date(NOW - ms).toISOString();
const keys = (prs: Array<{ ref: { number: number } }>) => prs.map((p) => p.ref.number);

const risk = (score: number, tier: "low" | "medium" | "high") => ({ score, tier, reasons: [], pathsKnown: true });

describe("risk sort, filter and next reviewable", () => {
  const prs = [
    makePr(1, { risk: risk(1, "low"), createdAt: ago(9 * DAY_MS) }),
    makePr(2, { risk: risk(5, "high"), createdAt: ago(2 * DAY_MS) }),
    makePr(3, { risk: risk(5, "high"), createdAt: ago(6 * DAY_MS) }),
    makePr(4, { createdAt: ago(20 * DAY_MS) }),
  ];
  it("score desc, then older first, unknown last", () => expect(keys(sortPrs(prs, "risk"))).toEqual([3, 2, 1, 4]));
  it("risk filter keeps one tier and drops unscored PRs", () =>
    expect(keys(filterPrs(prs, { ...NO_FILTERS, risk: "high" }, NOW))).toEqual([2, 3]));
  it("next reviewable skips reviewed PRs, drafts and my own PRs", () => {
    const me = [{ forge: "github" as const, host: "github.com", login: "me" }];
    const mine = { author: { login: "me", isBot: false, avatarUrl: null } };
    const list = [
      makePr(1, { myState: "reviewed" }),
      makePr(2, { draft: true }),
      makePr(5, mine),
      makePr(3, { myState: "changedSinceReview" }),
    ];
    expect(nextReviewable(list, me)?.ref.number).toBe(3);
    expect(nextReviewable(list.slice(0, 3), me)).toBeUndefined();
  });
  it("my PR is judged by the author login, also in the Done and Snoozed views", () => {
    const me = [{ forge: "github" as const, host: "github.com", login: "me" }];
    const mine = { author: { login: "me", isBot: false, avatarUrl: null } };
    const list = [makePr(1, { ...mine, section: "done" }), makePr(2, { ...mine, section: "snoozed" }), makePr(3, { section: "mine" })];
    // Not in the "mine" section, still mine; in the "mine" section by another author, not mine.
    expect(nextReviewable(list, me)?.ref.number).toBe(3);
  });
});

describe("sort", () => {
  const prs = [
    makePr(1, { updatedAt: ago(5 * HOUR), createdAt: ago(1 * DAY_MS), additions: 10, deletions: 0, repo: "b/zed" }),
    makePr(2, { updatedAt: ago(1 * HOUR), createdAt: ago(9 * DAY_MS), additions: 500, deletions: 100, repo: "a/api" }),
    makePr(3, { updatedAt: ago(3 * HOUR), createdAt: ago(5 * DAY_MS), additions: 40, deletions: 40, repo: "a/api" }),
  ];
  it("newest activity: updatedAt desc", () => expect(keys(sortPrs(prs, "newestActivity"))).toEqual([2, 3, 1]));
  it("oldest: createdAt asc", () => expect(keys(sortPrs(prs, "oldest"))).toEqual([2, 3, 1]));
  it("size: lines changed desc", () => expect(keys(sortPrs(prs, "size"))).toEqual([2, 3, 1]));
  it("repo: name asc, then newest", () => expect(keys(sortPrs(prs, "repo"))).toEqual([2, 3, 1]));
  it("each sort orders differently when the data differs", () => {
    const p = [
      makePr(1, { updatedAt: ago(1 * HOUR), createdAt: ago(1 * DAY_MS), additions: 5, repo: "z/z" }),
      makePr(2, { updatedAt: ago(2 * HOUR), createdAt: ago(8 * DAY_MS), additions: 900, repo: "m/m" }),
      makePr(3, { updatedAt: ago(3 * HOUR), createdAt: ago(4 * DAY_MS), additions: 100, repo: "a/a" }),
    ];
    expect(keys(sortPrs(p, "newestActivity"))).toEqual([1, 2, 3]);
    expect(keys(sortPrs(p, "oldest"))).toEqual([2, 3, 1]);
    expect(keys(sortPrs(p, "size"))).toEqual([2, 3, 1]);
    expect(keys(sortPrs(p, "repo"))).toEqual([3, 2, 1]);
  });
  it("does not mutate the input", () => {
    const copy = [...prs];
    sortPrs(prs, "oldest");
    expect(prs).toEqual(copy);
  });
});

describe("filters", () => {
  const prs = [
    makePr(1, { repo: "acme/web", additions: 10, deletions: 10 }), // S
    makePr(2, { repo: "acme/api", additions: 100, deletions: 100, author: { login: "dependabot", isBot: true, avatarUrl: null } }), // M
    makePr(3, { additions: 500, deletions: 100, ciState: "failure", draft: true }), // L
    makePr(4, { additions: 900, deletions: 100, createdAt: ago(10 * 60 * 1000) }), // XL, < 1 day
    makePr(5, { createdAt: ago(30 * DAY_MS), author: { login: "zed", isBot: false, avatarUrl: null }, ciState: "pending" }),
  ];
  const run = (over: Partial<typeof NO_FILTERS>) => keys(filterPrs(prs, { ...NO_FILTERS, ...over }, NOW));

  it("repo", () => expect(run({ repo: "acme/api" })).toEqual([2]));
  it("author", () => expect(run({ author: "zed" })).toEqual([5]));
  it("bot only / hide", () => {
    expect(run({ bot: "only" })).toEqual([2]);
    expect(run({ bot: "hide" })).toEqual([1, 3, 4, 5]);
  });
  it("size buckets S < 50, M < 250, L < 1000, XL", () => {
    expect(run({ size: "S" })).toEqual([1, 5]);
    expect(run({ size: "M" })).toEqual([2]);
    expect(run({ size: "L" })).toEqual([3]);
    expect(run({ size: "XL" })).toEqual([4]);
  });
  it("CI", () => {
    expect(run({ ci: "failure" })).toEqual([3]);
    expect(run({ ci: "pending" })).toEqual([5]);
  });
  it("draft only / hide", () => {
    expect(run({ draft: "only" })).toEqual([3]);
    expect(run({ draft: "hide" })).toEqual([1, 2, 4, 5]);
  });
  it("age < 1 day, < 1 week, older", () => {
    expect(run({ age: "day" })).toEqual([4]);
    expect(run({ age: "week" })).toEqual([1, 2, 3]);
    expect(run({ age: "older" })).toEqual([5]);
  });
  it("search matches title, repo, author and number", () => {
    expect(run({ search: "dependabot" })).toEqual([2]);
    expect(run({ search: "#4" })).toEqual([4]);
    expect(run({ search: "acme/api number" })).toEqual([2]);
    expect(run({ search: "nope" })).toEqual([]);
  });
  it("combines filters", () => expect(run({ bot: "hide", size: "S" })).toEqual([1, 5]));
});

describe("sections", () => {
  const prs = [
    makePr(1, { section: "reviewRequested" }),
    makePr(2, { section: "reviewRequested", sections: ["reviewRequested", "mine"] }),
    makePr(3, { section: "done" }),
    makePr(4, { section: "snoozed", repo: "acme/api" }),
  ];
  it("counts every section, zero included", () => {
    expect(sectionCounts(prs)).toEqual({
      reviewRequested: 2,
      changesSinceReview: 0,
      mine: 1,
      watched: 0,
      watchedAuthor: 0,
      done: 1,
      snoozed: 1,
    });
  });
  it("visible list is the section only", () => {
    expect(keys(visiblePrs(prs, "done", NO_FILTERS, "newestActivity", NOW))).toEqual([3]);
  });
  it("repo and drafts filters work in the People section", () => {
    const people = [
      makePr(10, { section: "watchedAuthor", repo: "acme/web" }),
      makePr(11, { section: "watchedAuthor", repo: "acme/api", draft: true }),
      makePr(12, { section: "mine", repo: "acme/api" }),
    ];
    expect(keys(visiblePrs(people, "watchedAuthor", NO_FILTERS, "newestActivity", NOW)).sort()).toEqual([10, 11]);
    expect(keys(visiblePrs(people, "watchedAuthor", { ...NO_FILTERS, repo: "acme/api" }, "newestActivity", NOW))).toEqual([11]);
    expect(keys(visiblePrs(people, "watchedAuthor", { ...NO_FILTERS, draft: "hide" }, "newestActivity", NOW))).toEqual([10]);
  });
  it("repo counts", () => {
    expect(repoCounts(prs)).toEqual([
      { repo: "acme/api", count: 1, forge: "github" },
      { repo: "acme/web", count: 3, forge: "github" },
    ]);
  });
  it("forge filter keeps one forge", () => {
    const mixed = [
      makePr(1, { section: "mine" }),
      makePr(2, { section: "mine", ref: { forge: "bitbucket", host: "bitbucket.org", owner: "payco", repo: "billing", number: 2 }, repo: "payco/billing" }),
    ];
    const f = (forge: "github" | "bitbucket" | null) => visiblePrs(mixed, "mine", { ...NO_FILTERS, forge }, "newestActivity", NOW).map((p) => p.ref.number);
    expect(f(null).sort()).toEqual([1, 2]);
    expect(f("bitbucket")).toEqual([2]);
    expect(f("github")).toEqual([1]);
    expect(repoCounts(mixed)).toEqual([
      { repo: "acme/web", count: 1, forge: "github" },
      { repo: "payco/billing", count: 1, forge: "bitbucket" },
    ]);
  });
});

describe("local updates", () => {
  const pr = makePr(1, { sections: ["reviewRequested"] });
  it("done moves to Done, undone leaves it", () => {
    const done = applyLocal([pr], pr.prKey, { done: true });
    expect(done[0]?.sections).toEqual(["done"]);
    expect(applyLocal(done, pr.prKey, { done: false })[0]?.sections).toEqual([]);
  });
  it("snooze moves to Snoozed, null clears", () => {
    const s = applyLocal([pr], pr.prKey, { snooze: { untilUpdate: true } });
    expect(s[0]?.sections).toEqual(["snoozed"]);
    expect(applyLocal(s, pr.prKey, { snooze: null })[0]?.sections).toEqual([]);
  });
});

describe("snooze choices", () => {
  it("1 hour, tomorrow 9:00, next Monday 9:00, until update", () => {
    const wed = new Date(2026, 11, 9, 15, 30); // Wed 9 Dec 2026
    const c = snoozeChoices(wed);
    expect(c.map((x) => x.id)).toEqual(["hour", "tomorrow", "monday", "update"]);
    expect(Date.parse(c[0]!.body.snooze!.until!) - wed.getTime()).toBe(HOUR);
    const tomorrow = new Date(c[1]!.body.snooze!.until!);
    expect([tomorrow.getDate(), tomorrow.getHours(), tomorrow.getMinutes()]).toEqual([10, 9, 0]);
    const monday = new Date(c[2]!.body.snooze!.until!);
    expect([monday.getDay(), monday.getDate(), monday.getHours()]).toEqual([1, 14, 9]);
    expect(c[3]!.body).toEqual({ snooze: { untilUpdate: true } });
  });
  it("on a Monday, next Monday is a week away", () => {
    const mon = new Date(2026, 11, 7, 8, 0);
    expect(new Date(snoozeChoices(mon)[2]!.body.snooze!.until!).getDate()).toBe(14);
  });
});

describe("time helpers", () => {
  it("stale after 2 x 60 s", () => {
    expect(isStale(NOW - 119_000, NOW)).toBe(false);
    expect(isStale(NOW - 121_000, NOW)).toBe(true);
  });
  it("short age", () => {
    expect(shortAge(ago(12 * 60_000), NOW)).toBe("12 m");
    expect(shortAge(ago(5 * HOUR), NOW)).toBe("5 h");
    expect(shortAge(ago(3 * DAY_MS), NOW)).toBe("3 d");
  });
});

describe("bulk helpers (M7)", () => {
  const a = { id: 1, title: "A", kind: "bot_bump" } as const;
  const b = { id: 2, title: "B", kind: "same_title" } as const;

  it("clusterBadge: first title, count of the others, all titles", () => {
    expect(clusterBadge(makePr(1))).toBeNull();
    expect(clusterBadge(makePr(1, { clusters: [a, b] }))).toEqual({ text: "A", more: 1, all: "A\nB" });
  });

  it("clusterBadge in a cluster group leaves out the group's own cluster", () => {
    expect(clusterBadge(makePr(1, { clusters: [a] }), a.id)).toBeNull();
    expect(clusterBadge(makePr(1, { clusters: [a, b] }), a.id)).toEqual({ text: "B", more: 0, all: "B" });
    expect(clusterBadge(makePr(1, { clusters: [a] }), null)).toEqual({ text: "A", more: 0, all: "A" });
  });

  it("groupByCluster lists a row under each cluster and the rest last", () => {
    const groups = groupByCluster([makePr(1, { clusters: [a, b] }), makePr(2), makePr(3, { clusters: [b] })]);
    expect(groups.map((g) => [g.id, g.title, keys(g.prs)])).toEqual([
      [1, "A", [1]],
      [2, "B", [1, 3]],
      [null, "Not in a cluster", [2]],
    ]);
  });

  it("rangeKeys and pruneSelection", () => {
    const prs = [makePr(1), makePr(2), makePr(3)];
    expect(rangeKeys(prs, prs[2]!.prKey, prs[0]!.prKey)).toEqual(prs.map((p) => p.prKey));
    expect(rangeKeys(prs, null, prs[1]!.prKey)).toEqual([prs[1]!.prKey]);
    const sel = new Set([prs[0]!.prKey, "gone"]);
    expect([...pruneSelection(sel, prs)]).toEqual([prs[0]!.prKey]);
    const same = new Set([prs[0]!.prKey]);
    expect(pruneSelection(same, prs)).toBe(same);
  });

  it("tagCalls groups PRs with the same change", () => {
    expect(
      tagCalls([
        { prKey: "p1", prev: ["x"], next: ["x", "bug"] },
        { prKey: "p2", prev: [], next: ["bug"] },
        { prKey: "p3", prev: ["x"], next: ["x"] },
        { prKey: "p4", prev: ["old"], next: [] },
      ]),
    ).toEqual([
      { prKeys: ["p1", "p2"], add: ["bug"], remove: [] },
      { prKeys: ["p4"], add: [], remove: ["old"] },
    ]);
  });
});

describe("pickInitialSection", () => {
  const zero = sectionCounts([]);
  it("keeps Review requested when it has PRs or everything is empty", () => {
    expect(pickInitialSection({ ...zero, reviewRequested: 2, mine: 5 })).toBeNull();
    expect(pickInitialSection(zero)).toBeNull();
  });
  it("picks the first non-empty section in sidebar order", () => {
    expect(pickInitialSection({ ...zero, mine: 3, watched: 12 })).toBe("mine");
    expect(pickInitialSection({ ...zero, changesSinceReview: 1, mine: 3 })).toBe("changesSinceReview");
  });
  it("skips Done and Snoozed", () => {
    expect(pickInitialSection({ ...zero, done: 4, snoozed: 1 })).toBeNull();
  });
});
