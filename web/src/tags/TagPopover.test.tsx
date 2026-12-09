import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Forge } from "../generated/Forge";
import { expectAllHooked } from "../test/hooks";
import { TagPopover, type TagTarget } from "./TagPopover";

vi.mock("../keys/KeysProvider", () => ({ useScope: () => {}, useKeyHandlers: () => {} }));

interface Call {
  method: string;
  url: string;
  body: unknown;
}

let calls: Call[];
let counts: Array<{ tag: string; count: number; github: number; bitbucket: number }>;
let renameStatus: number;
/** PUT answers: status per call number (default 200) and an optional gate that holds the n-th PUT. */
let putStatus: (n: number) => number;
let putGate: (n: number) => Promise<void> | undefined;

beforeEach(() => {
  calls = [];
  renameStatus = 200;
  putStatus = () => 200;
  putGate = () => undefined;
  counts = [
    { tag: "billing", count: 4, github: 4, bitbucket: 0 },
    { tag: "flaky-test", count: 2, github: 1, bitbucket: 1 },
    { tag: "urgent", count: 6, github: 4, bitbucket: 2 },
  ];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      const method = init?.method ?? "GET";
      const body = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ method, url, body });
      let data: unknown = {};
      let status = 200;
      if (url === "/api/tags") data = { tags: counts };
      else if (method === "PUT") {
        const n = calls.filter((c) => c.method === "PUT").length;
        await putGate(n);
        status = putStatus(n);
        data = status === 200 ? { tags: (body as { tags: string[] }).tags } : { message: "disk full" };
      }
      else if (method === "PATCH") {
        status = renameStatus;
        data = renameStatus === 200 ? { prs: 6 } : { code: "tag_exists", message: "tag exists" };
      } else if (method === "DELETE") data = { prs: 6 };
      return new Response(JSON.stringify(data), { status, headers: { "content-type": "application/json" } });
    }),
  );
});
afterEach(cleanup);

const target = (n: number, tags: string[], forge: Forge = "github"): TagTarget => ({
  prKey: `k${n}`,
  ref: `acme/api #${4410 + n}`,
  forge,
  tags,
  labels: forge === "github" ? [{ name: "auth", color: "0e8a16" }, { name: "bug", color: "d73a4a" }] : [],
});

function renderPopover(targets: TagTarget[], extra: { onRenamed?: (a: string, b: string) => void; onDeleted?: (t: string) => void } = {}) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const anchor = { current: { getBoundingClientRect: () => new DOMRect(0, 0, 10, 10) } };
  const utils = render(
    <QueryClientProvider client={qc}>
      <TagPopover open onOpenChange={() => {}} anchor={anchor} targets={targets} {...extra} />
    </QueryClientProvider>,
  );
  return utils;
}

const pop = () => screen.getByRole("dialog");
const q = (hook: string) => pop().querySelector<HTMLElement>(`[data-prr="${hook}"]`);
const qa = (hook: string) => Array.from(pop().querySelectorAll<HTMLElement>(`[data-prr="${hook}"]`));
const field = () => screen.getByLabelText("Find or create a tag") as HTMLInputElement;
const puts = () => calls.filter((c) => c.method === "PUT");
const rows = () => qa("tags.popover.item").map((r) => r.getAttribute("data-tag"));

async function ready(n = 3) {
  await waitFor(() => expect(qa("tags.popover.item").length).toBe(n));
}

describe("tag popover", () => {
  it("lists your tags with counts and checks the ones on the PR", async () => {
    renderPopover([target(1, ["urgent"])]);
    await ready();
    expect(rows()).toEqual(["billing", "flaky-test", "urgent"]);
    const urgent = qa("tags.popover.item")[2]!;
    expect(urgent).toHaveAttribute("aria-selected", "true");
    expect(within(urgent).getByText("6 PRs")).toBeInTheDocument();
    expect(qa("tags.popover.item")[0]).toHaveAttribute("aria-selected", "false");
    expect(q("tags.popover.header.ref")).toHaveTextContent("acme/api #4411");
    expect(qa("tags.popover.labels.chip")).toHaveLength(2);
    expect(q("tags.popover.footer")).toHaveTextContent("toggle");
  });

  it("applies a toggle at once, with no save button", async () => {
    renderPopover([target(1, ["urgent"])]);
    await ready();
    fireEvent.click(qa("tags.popover.item")[0]!);
    await waitFor(() => expect(puts()).toHaveLength(1));
    expect(puts()[0]).toMatchObject({ url: "/api/prs/k1/tags", body: { tags: ["urgent", "billing"] } });
    expect(qa("tags.popover.item")[0]).toHaveAttribute("aria-selected", "true");
    fireEvent.click(qa("tags.popover.item")[2]!);
    await waitFor(() => expect(puts()).toHaveLength(2));
    expect(puts()[1]?.body).toEqual({ tags: ["billing"] });
    expect(screen.queryByRole("button", { name: /save/i })).toBeNull();
  });

  it("create: shows the exact chip last and creates on Enter", async () => {
    renderPopover([target(1, [])]);
    await ready();
    fireEvent.change(field(), { target: { value: "sec" } });
    expect(q("tags.popover.input.count")).toHaveTextContent("3 / 32");
    const create = q("tags.popover.item-create")!;
    expect(create).toHaveAttribute("data-current");
    expect(within(create).getByText("sec")).toBeInTheDocument();
    expect(q("tags.popover.footer")).toHaveTextContent("create and add");
    fireEvent.keyDown(field(), { key: "Enter" });
    await waitFor(() => expect(puts()).toHaveLength(1));
    expect(puts()[0]?.body).toEqual({ tags: ["sec"] });
    expect(field().value).toBe("");
  });

  it("exists: matches case-insensitively, explains it, and Enter removes the tag", async () => {
    renderPopover([target(1, ["urgent"])]);
    await ready();
    fireEvent.change(field(), { target: { value: "Urgent" } });
    expect(q("tags.popover.item-create")).toBeNull();
    expect(q("tags.popover.note")).toHaveTextContent("“Urgent” is the same tag as “urgent”. No duplicate is created.");
    expect(q("tags.popover.footer")).toHaveTextContent("remove from this PR");
    fireEvent.keyDown(field(), { key: "Enter" });
    await waitFor(() => expect(puts()).toHaveLength(1));
    expect(puts()[0]?.body).toEqual({ tags: [] });
  });

  it("too long: red field, counter, disabled create row, Enter does nothing", async () => {
    renderPopover([target(1, [])]);
    await ready();
    const long = "needs-a-second-look-from-security";
    expect(long).toHaveLength(33);
    fireEvent.change(field(), { target: { value: long } });
    expect(q("tags.popover.input")).toHaveAttribute("data-invalid");
    expect(q("tags.popover.input.count")).toHaveTextContent("33 / 32");
    expect(q("tags.popover.error")).toHaveTextContent("Tags can be 1 to 32 characters. Shorten it to create it.");
    expect(q("tags.popover.item-create")).toHaveAttribute("data-disabled");
    expect(q("tags.popover.item-create.note")).toHaveTextContent("unavailable");
    fireEvent.keyDown(field(), { key: "Enter" });
    expect(puts()).toHaveLength(0);
    // exactly 32 is fine
    fireEvent.change(field(), { target: { value: "x".repeat(32) } });
    expect(q("tags.popover.item-create")).not.toHaveAttribute("data-disabled");
  });

  it("empty: explains the first use and still shows the GitHub labels", async () => {
    counts = [];
    renderPopover([target(1, [])]);
    await waitFor(() => expect(q("tags.popover.empty")).not.toBeNull());
    expect(q("tags.popover.empty.title")).toHaveTextContent("No tags yet");
    expect(field()).toHaveAttribute("placeholder", "Name your first tag…");
    expect(qa("tags.popover.labels.chip")).toHaveLength(2);
    expect(q("tags.popover.footer")).toHaveTextContent("create and add");
  });

  it("a Bitbucket PR shows no GitHub labels block", async () => {
    renderPopover([target(1, ["urgent"], "bitbucket")]);
    await ready();
    expect(q("tags.popover.labels")).toBeNull();
  });

  it("mixed (bulk): all / n of m / none, toggling sets the tag on every PR", async () => {
    renderPopover([target(1, ["billing", "urgent"]), target(2, ["billing"], "bitbucket"), target(3, ["billing"])]);
    await ready();
    expect(q("tags.popover.header.ref")).toHaveTextContent("3 selected PRs (GH 2 · BB 1)");
    expect(pop()).toHaveAttribute("aria-label", "Tags for 3 selected PRs");
    const items = qa("tags.popover.item");
    expect(within(items[0]!).getByText("all 3")).toBeInTheDocument();
    expect(items[0]).toHaveAttribute("aria-selected", "true");
    expect(within(items[1]!).getByText("none")).toBeInTheDocument();
    expect(within(items[2]!).getByText("1 of 3")).toBeInTheDocument();
    expect(items[2]?.querySelector('[data-prr="tags.popover.item.checkbox"]')).toHaveAttribute("data-mixed");
    expect(qa("tags.popover.labels.chip")).toHaveLength(0);
    fireEvent.click(items[2]!);
    await waitFor(() => expect(puts()).toHaveLength(2));
    expect(puts().map((c) => c.url).sort()).toEqual(["/api/prs/k2/tags", "/api/prs/k3/tags"]);
    expect(puts()[0]?.body).toEqual({ tags: expect.arrayContaining(["billing", "urgent"]) });
    expect(within(qa("tags.popover.item")[2]!).getByText("all 3")).toBeInTheDocument();
  });

  it("scrolls a long list: the cut-off cue counts the hidden tags", async () => {
    counts = Array.from({ length: 9 }, (_, i) => ({ tag: `tag-${i}`, count: i + 1, github: i + 1, bitbucket: 0 }));
    renderPopover([target(1, [])]);
    await ready(9);
    expect(q("tags.popover.more.text")).toHaveTextContent("5 more · scroll");
  });

  it("every element carries a data-prr hook", async () => {
    renderPopover([target(1, ["urgent"])]);
    await ready();
    fireEvent.change(field(), { target: { value: "sec" } });
    expectAllHooked(pop());
  });
});

describe("saving", () => {
  it("a failed save puts the popover back to what the server has and shows the error", async () => {
    putStatus = () => 500;
    renderPopover([target(1, ["urgent"])]);
    await ready();
    fireEvent.click(qa("tags.popover.item")[0]!); // add billing
    await waitFor(() => expect(q("tags.popover.save-error")).not.toBeNull());
    expect(q("tags.popover.save-error")).toHaveTextContent("Could not save the tags: disk full");
    expect(qa("tags.popover.item")[0]).toHaveAttribute("aria-selected", "false");
    expect(qa("tags.popover.item")[2]).toHaveAttribute("aria-selected", "true");
    // the next toggle sends the list the server really has, not the failed one
    putStatus = () => 200;
    fireEvent.click(qa("tags.popover.item")[1]!); // add flaky-test
    await waitFor(() => expect(puts()).toHaveLength(2));
    expect(puts()[1]?.body).toEqual({ tags: ["urgent", "flaky-test"] });
    expect(q("tags.popover.save-error")).toBeNull();
  });

  it("fast toggles go out one at a time, the last state the user chose is sent last", async () => {
    let release!: () => void;
    const hold = new Promise<void>((r) => (release = r));
    putGate = (n) => (n === 1 ? hold : undefined);
    renderPopover([target(1, [])]);
    await ready();
    fireEvent.click(qa("tags.popover.item")[0]!); // billing on, held
    fireEvent.click(qa("tags.popover.item")[1]!); // flaky-test on
    fireEvent.click(qa("tags.popover.item")[0]!); // billing off again
    await waitFor(() => expect(puts()).toHaveLength(1));
    // nothing else is sent while the first request is out
    await new Promise((r) => setTimeout(r, 30));
    expect(puts()).toHaveLength(1);
    release();
    await waitFor(() => expect(puts()).toHaveLength(2));
    expect(puts()[0]?.body).toEqual({ tags: ["billing"] });
    expect(puts()[1]?.body).toEqual({ tags: ["flaky-test"] });
    await new Promise((r) => setTimeout(r, 30));
    expect(puts()).toHaveLength(2);
  });
});

describe("manage a tag on all PRs", () => {
  it("tells the page about a rename and a delete", async () => {
    const renamed: Array<[string, string]> = [];
    const deleted: string[] = [];
    renderPopover([target(1, ["urgent"])], { onRenamed: (a, b) => renamed.push([a, b]), onDeleted: (t) => deleted.push(t) });
    await ready();
    fireEvent.click(within(qa("tags.popover.item")[2]!).getByRole("button", { name: "Actions for tag urgent" }));
    fireEvent.click(screen.getByText("Rename…"));
    const input = screen.getByLabelText("New name for tag urgent");
    fireEvent.change(input, { target: { value: "asap" } });
    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => expect(renamed).toEqual([["urgent", "asap"]]));
    fireEvent.click(within(qa("tags.popover.item")[0]!).getByRole("button", { name: /Actions for tag/ }));
    fireEvent.click(screen.getByText("Delete tag…"));
    fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: /Delete tag/ }));
    await waitFor(() => expect(deleted).toHaveLength(1));
  });

  const openMenu = async () => {
    renderPopover([target(1, ["urgent"])]);
    await ready();
    fireEvent.click(within(qa("tags.popover.item")[2]!).getByRole("button", { name: "Actions for tag urgent" }));
  };

  it("the ⋯ button opens Rename and Delete", async () => {
    await openMenu();
    const menu = screen.getByRole("menu", { name: "Actions for tag urgent" });
    expect(within(menu).getByText("Rename…")).toBeInTheDocument();
    expect(within(menu).getByText("Delete tag…")).toBeInTheDocument();
    expect(within(menu).getByText("F2")).toBeInTheDocument();
    expect(q("tags.popover.footer")).toHaveTextContent("applies to all PRs");
  });

  it("→ at the end of the text box opens the same menu for the current row", async () => {
    renderPopover([target(1, ["urgent"])]);
    await ready();
    fireEvent.keyDown(field(), { key: "ArrowDown" });
    fireEvent.keyDown(field(), { key: "ArrowDown" });
    fireEvent.keyDown(field(), { key: "ArrowRight" });
    expect(screen.getByRole("menu", { name: "Actions for tag urgent" })).toBeInTheDocument();
    // Esc steps back to the list instead of closing the popover
    fireEvent.keyDown(field(), { key: "ArrowLeft" });
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("rename: inline field, the old name selected, Enter saves on every PR", async () => {
    await openMenu();
    fireEvent.click(screen.getByText("Rename…"));
    const input = screen.getByLabelText("New name for tag urgent") as HTMLInputElement;
    expect(input.value).toBe("urgent");
    expect(q("tags.popover.note")).toHaveTextContent("Renames “urgent” on all 6 PRs. Nothing is sent to GitHub or Bitbucket.");
    fireEvent.change(input, { target: { value: "urgent-now" } });
    expect(q("tags.popover.rename.count")).toHaveTextContent("10 / 32");
    expect(q("tags.popover.footer")).toHaveTextContent("save");
    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => expect(calls.some((c) => c.method === "PATCH")).toBe(true));
    const patch = calls.find((c) => c.method === "PATCH")!;
    expect(patch).toMatchObject({ url: "/api/tags/urgent", body: { name: "urgent-now" } });
    await waitFor(() => expect(screen.queryByLabelText("New name for tag urgent")).toBeNull());
  });

  it("rename to a name that exists: red field, message, Enter does nothing", async () => {
    await openMenu();
    fireEvent.click(screen.getByText("Rename…"));
    const input = screen.getByLabelText("New name for tag urgent");
    fireEvent.change(input, { target: { value: "Billing" } });
    expect(q("tags.popover.rename")).toHaveAttribute("data-invalid");
    expect(q("tags.popover.error")).toHaveTextContent("“billing” already exists (names are compared without case). Pick another name.");
    expect(q("tags.popover.footer")).toHaveTextContent("save (unavailable)");
    fireEvent.keyDown(input, { key: "Enter" });
    expect(calls.some((c) => c.method === "PATCH")).toBe(false);
  });

  it("a case-only change of the same tag is allowed; the server's 409 shows the same message", async () => {
    await openMenu();
    fireEvent.click(screen.getByText("Rename…"));
    const input = screen.getByLabelText("New name for tag urgent");
    fireEvent.change(input, { target: { value: "URGENT" } });
    expect(q("tags.popover.error")).toBeNull();
    renameStatus = 409;
    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => expect(q("tags.popover.error")).not.toBeNull());
    expect(q("tags.popover.error")).toHaveTextContent("already exists");
  });

  it("delete: inline confirm names the PR count, focus starts on Cancel, Delete removes the tag", async () => {
    await openMenu();
    fireEvent.click(screen.getByText("Delete tag…"));
    const confirm = screen.getByRole("alertdialog", { name: "Delete tag urgent" });
    expect(confirm).toHaveTextContent("6 PRs (GH 4 · BB 2) on this machine");
    expect(confirm).toHaveTextContent("GitHub and Bitbucket are not touched");
    await waitFor(() => expect(within(confirm).getByRole("button", { name: /Cancel/ })).toHaveFocus());
    expect(calls.some((c) => c.method === "DELETE")).toBe(false);
    fireEvent.click(within(confirm).getByRole("button", { name: /Delete tag/ }));
    await waitFor(() => expect(calls.some((c) => c.method === "DELETE")).toBe(true));
    expect(calls.find((c) => c.method === "DELETE")?.url).toBe("/api/tags/urgent");
  });

  it("a one-PR tag says 1 PR", async () => {
    counts = [{ tag: "urgent", count: 1, github: 1, bitbucket: 0 }];
    renderPopover([target(1, ["urgent"])]);
    await ready(1);
    fireEvent.click(within(qa("tags.popover.item")[0]!).getByRole("button", { name: "Actions for tag urgent" }));
    fireEvent.click(screen.getByText("Delete tag…"));
    expect(screen.getByRole("alertdialog")).toHaveTextContent("removed from 1 PR (GH 1) on this machine");
  });
});
