import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { NO_FILTERS, filterPrs, filtersActive, renameInTagFilter, tagCounts, type Filters } from "../pages/inbox/model";
import { makePr, NOW } from "../pages/inbox/testkit";
import { expectAllHooked } from "../test/hooks";
import { RowTags } from "./TagChips";
import { TagFilter, type TagFilterValue } from "./TagFilter";
import { popoverView, renameProblem, rowChips, tagError, tagLength } from "./model";

vi.mock("../keys/KeysProvider", () => ({ useScope: () => {}, useKeyHandlers: () => {} }));
afterEach(cleanup);

const prs = [
  makePr(1, { localTags: ["Urgent", "billing"] }),
  makePr(2, { localTags: ["billing"] }),
  makePr(3, { localTags: [] }),
  makePr(4, { localTags: ["flaky-test"] }),
];
const nums = (list: Array<{ ref: { number: number } }>) => list.map((p) => p.ref.number);

describe("tag filter model", () => {
  it("matches any selected tag, ignoring case", () => {
    const f: Filters = { ...NO_FILTERS, tags: ["urgent", "FLAKY-TEST"] };
    expect(nums(filterPrs(prs, f, NOW))).toEqual([1, 4]);
  });
  it("No tag keeps the PRs without tags, and combines with tags", () => {
    expect(nums(filterPrs(prs, { ...NO_FILTERS, noTag: true }, NOW))).toEqual([3]);
    expect(nums(filterPrs(prs, { ...NO_FILTERS, noTag: true, tags: ["billing"] }, NOW))).toEqual([1, 2, 3]);
  });
  it("no selection keeps every PR and counts as no filter", () => {
    expect(filterPrs(prs, NO_FILTERS, NOW)).toHaveLength(4);
    expect(filtersActive(NO_FILTERS)).toBe(false);
    expect(filtersActive({ ...NO_FILTERS, tags: [] })).toBe(false);
    expect(filtersActive({ ...NO_FILTERS, tags: ["a"] })).toBe(true);
    expect(filtersActive({ ...NO_FILTERS, noTag: true })).toBe(true);
  });
  it("counts the PRs of the view per tag (case-insensitive) and those without", () => {
    expect(tagCounts(prs)).toEqual({
      tags: [
        { tag: "billing", count: 2 },
        { tag: "flaky-test", count: 1 },
        { tag: "Urgent", count: 1 },
      ],
      none: 1,
    });
  });
});

describe("Tag filter follows a rename or delete", () => {
  const f: Filters = { ...NO_FILTERS, tags: ["Urgent", "billing"], noTag: true };
  it("a rename swaps the name, ignoring case", () => {
    expect(renameInTagFilter(f, "urgent", "asap").tags).toEqual(["asap", "billing"]);
    expect(renameInTagFilter(f, "URGENT", "Urgent!").noTag).toBe(true);
  });
  it("a delete drops the name", () => {
    expect(renameInTagFilter(f, "urgent", null).tags).toEqual(["billing"]);
    expect(filtersActive(renameInTagFilter({ ...NO_FILTERS, tags: ["x"] }, "x", null))).toBe(false);
  });
  it("renaming onto a tag already selected does not duplicate it", () => {
    expect(renameInTagFilter(f, "urgent", "BILLING").tags).toEqual(["BILLING"]);
  });
  it("returns the same object when the filter does not name the tag", () => {
    expect(renameInTagFilter(f, "other", "x")).toBe(f);
  });
});

describe("tag rules", () => {
  it("1 to 32 characters once trimmed", () => {
    expect(tagError("  ")).toBe("empty");
    expect(tagError("a")).toBeNull();
    expect(tagError(` ${"x".repeat(32)} `)).toBeNull();
    expect(tagError("x".repeat(33))).toBe("long");
  });
  it("counts characters like the server (code points), not UTF-16 units", () => {
    expect(tagLength("😀")).toBe(1);
    expect(tagError("😀".repeat(32))).toBeNull();
    expect(tagError("😀".repeat(33))).toBe("long");
    expect(tagLength(" Über ")).toBe(4);
  });
  it("popover rows: create is last and current; an exact match is current and has no create row", () => {
    const known = ["billing", "security-review", "urgent"];
    const typed = popoverView(known, "sec");
    expect(typed.entries.map((e) => e.kind)).toEqual(["tag", "create"]);
    expect(typed.start).toBe(1);
    const dup = popoverView(known, "Urgent");
    expect(dup.entries.every((e) => e.kind === "tag")).toBe(true);
    expect(dup.sameAs).toBe("urgent");
    expect(dup.start).toBe(0);
    expect(popoverView(known, "x".repeat(33)).error).toBe("long");
    expect(popoverView(known, "").entries).toHaveLength(3);
  });
  it("rename allows a case-only change and refuses another tag's name", () => {
    expect(renameProblem(["billing", "urgent"], "urgent", "URGENT")).toBeNull();
    expect(renameProblem(["billing", "urgent"], "urgent", "Billing")).toBe("exists");
    expect(renameProblem(["billing", "urgent"], "urgent", "")).toBe("empty");
  });
});

describe("row chips", () => {
  const labels = [
    { name: "auth", color: "0e8a16" },
    { name: "bug", color: "d73a4a" },
  ];
  it("shows two items at most, tags first; with more, one chip and +N listing the rest", () => {
    expect(rowChips(["urgent"], []).shown).toHaveLength(1);
    expect(rowChips(["urgent"], labels.slice(0, 1)).more).toBeNull();
    const many = rowChips(["urgent"], labels);
    expect(many.shown).toEqual([{ kind: "tag", name: "urgent" }]);
    expect(many.more).toEqual({ n: 2, title: "auth, bug (GitHub labels)" });
  });
  it("renders tag and label chips with the mockup hooks", () => {
    const { container } = render(<RowTags tags={["urgent", "billing"]} labels={labels} />);
    expect(container.querySelectorAll('[data-prr="inbox.list.row.tags.tag"]')).toHaveLength(1);
    expect(screen.getByText("+3")).toHaveAttribute("title", "billing, auth, bug");
    expectAllHooked(container);
    cleanup();
    const only = render(<RowTags tags={[]} labels={labels} />);
    expect(only.container.querySelectorAll('[data-prr="inbox.list.row.tags.label"]')).toHaveLength(2);
    expect(only.container.querySelector('[data-prr="inbox.list.row.tags.label.dot"]')).toHaveStyle({ "--lc": "#0e8a16" });
  });
  it("renders nothing without tags or labels", () => {
    const { container } = render(<RowTags tags={[]} labels={[]} />);
    expect(container).toBeEmptyDOMElement();
  });
});

describe("Tag filter in the toolbar", () => {
  const options = tagCounts(prs);
  function Harness({ seen }: { seen: TagFilterValue[] }) {
    const [value, setValue] = useState<TagFilterValue>({ tags: [], noTag: false });
    return (
      <TagFilter
        value={value}
        options={options}
        onChange={(v) => {
          seen.push(v);
          setValue(v);
        }}
      />
    );
  }

  it("is a multi-select with counts, a No tag entry and a Clear button", () => {
    const seen: TagFilterValue[] = [];
    render(<Harness seen={seen} />);
    const chip = screen.getByRole("button", { name: /Tag/ });
    expect(chip).toHaveTextContent("Tag ▾");
    fireEvent.click(chip);
    const dialog = screen.getByRole("dialog", { name: "Filter by tag" });
    const items = within(dialog).getAllByRole("option");
    expect(items.map((i) => i.textContent)).toEqual(["#billing2", "#flaky-test1", "#Urgent1", "No tag1"]);
    expect(within(dialog).getByText("Matches any selected tag")).toBeInTheDocument();
    fireEvent.click(items[0]!);
    fireEvent.click(items[3]!);
    expect(seen.at(-1)).toEqual({ tags: ["billing"], noTag: true });
    expect(screen.getByRole("button", { name: /Tag: 2/ })).toBeInTheDocument();
    expect(within(dialog).getAllByRole("option")[0]).toHaveAttribute("aria-selected", "true");
    fireEvent.click(within(dialog).getByRole("button", { name: "Clear" }));
    expect(seen.at(-1)).toEqual({ tags: [], noTag: false });
  });

  it("filters the list by what is typed and toggles with the keyboard", () => {
    const seen: TagFilterValue[] = [];
    render(<Harness seen={seen} />);
    fireEvent.click(screen.getByRole("button", { name: /Tag/ }));
    const input = screen.getByLabelText("Find a tag");
    fireEvent.change(input, { target: { value: "FLA" } });
    expect(screen.getAllByRole("option")).toHaveLength(1);
    fireEvent.keyDown(input, { key: "Enter" });
    expect(seen.at(-1)).toEqual({ tags: ["flaky-test"], noTag: false });
  });

  it("every element carries a data-prr hook", () => {
    render(<Harness seen={[]} />);
    fireEvent.click(screen.getByRole("button", { name: /Tag/ }));
    expectAllHooked(screen.getByRole("dialog", { name: "Filter by tag" }));
  });
});
