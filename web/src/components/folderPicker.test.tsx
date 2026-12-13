import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import type { FsDirs } from "../generated/FsDirs";
import { expectAllHooked } from "../test/hooks";
import { classifyError, filterDirs, FolderPicker, formatModified, parentOf, typeAheadIndex } from "./FolderPicker";

vi.mock("../keys/KeysProvider", () => ({ useScope: () => {} }));
const dirsMock = vi.fn<(path: string | null, hidden: boolean) => Promise<FsDirs>>();
vi.mock("../api/checkout", () => ({ fsApi: { dirs: (p: string | null, h: boolean) => dirsMock(p, h) } }));

const d = (name: string, isGit = false, modified: number | null = 1_700_000_000) => ({ name, isGit, modified });
const tree: Record<string, FsDirs> = {
  "/home/me": { path: "/home/me", parent: "/home", dirs: [d("alpha"), d("Beta", true), d("bravo"), d("charlie", true, null)] },
  "/home/me/alpha": { path: "/home/me/alpha", parent: "/home/me", dirs: [] },
  "/home/me/Beta": { path: "/home/me/Beta", parent: "/home/me", dirs: [d("inner")] },
  "/home": { path: "/home", parent: "/", dirs: [d("me")] },
};

beforeAll(() => {
  // jsdom has no layout: the dialog element is stubbed and scrolling is a no-op.
  HTMLDialogElement.prototype.showModal = function showModal(this: HTMLDialogElement) {
    this.setAttribute("open", "");
  };
  Element.prototype.scrollIntoView = () => {};
});

afterEach(() => {
  cleanup();
  dirsMock.mockReset();
});

function setup(initialPath: string | null = "/home/me") {
  dirsMock.mockImplementation(async (p) => {
    const hit = tree[p ?? "/home/me"];
    if (!hit) throw new Error(`${p} does not exist`);
    return hit;
  });
  const onChoose = vi.fn();
  const onClose = vi.fn();
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <FolderPicker initialPath={initialPath} title="Pick it" onChoose={onChoose} onClose={onClose} prr="t.picker" />
    </QueryClientProvider>,
  );
  const dlg = screen.getByRole("dialog", { name: "Choose folder", hidden: true });
  return { dlg, onChoose, onClose, user: userEvent.setup() };
}

describe("folder picker helpers", () => {
  it("parentOf walks up and stops at the root", () => {
    expect(parentOf("/a/b")).toBe("/a");
    expect(parentOf("/a")).toBe("/");
    expect(parentOf("/")).toBeNull();
    expect(parentOf("")).toBeNull();
  });

  it("filters by substring, ignoring case", () => {
    const all = [d("Alpha"), d("beta"), d("gamma")];
    expect(filterDirs(all, "  A").map((x) => x.name)).toEqual(["Alpha", "beta", "gamma"]);
    expect(filterDirs(all, "ph").map((x) => x.name)).toEqual(["Alpha"]);
    expect(filterDirs(all, "").length).toBe(3);
  });

  it("type-ahead finds the next name that starts with the typed text and wraps", () => {
    const names = ["alpha", "Beta", "bravo", "charlie"];
    expect(typeAheadIndex(names, "b", -1)).toBe(1);
    expect(typeAheadIndex(names, "b", 1)).toBe(2);
    expect(typeAheadIndex(names, "b", 2)).toBe(1);
    expect(typeAheadIndex(names, "br", 0)).toBe(2);
    expect(typeAheadIndex(names, "z", 0)).toBe(-1);
    expect(typeAheadIndex([], "a", 0)).toBe(-1);
  });

  it("sorts failures into not found, no access and other", () => {
    expect(classifyError(new Error("/x does not exist")).kind).toBe("missing");
    expect(classifyError(new Error("cannot read /x: Permission denied (os error 13)")).kind).toBe("denied");
    expect(classifyError(new Error("/x is not a folder")).title).toBe("That is not a folder");
    expect(classifyError(new Error("boom")).kind).toBe("other");
  });

  it("formats the modified time as time, Yesterday or a date", () => {
    const now = new Date(2026, 11, 13, 15, 0, 0);
    const at = (dt: Date) => Math.floor(dt.getTime() / 1000);
    expect(formatModified(null, now)).toBe("");
    expect(formatModified(at(new Date(2026, 11, 13, 9, 5)), now)).toMatch(/9|09/);
    expect(formatModified(at(new Date(2026, 11, 12, 23, 0)), now)).toBe("Yesterday");
    expect(formatModified(at(new Date(2026, 5, 3)), now)).not.toMatch(/2026/);
    expect(formatModified(at(new Date(2024, 5, 3)), now)).toMatch(/2024/);
  });
});

describe("folder picker dialog", () => {
  it("lists folders with a git marker, selects on click and names the selection on the button", async () => {
    const { dlg, user, onChoose } = setup();
    const list = await within(dlg).findByRole("listbox", { hidden: true });
    const opts = within(list).getAllByRole("option", { hidden: true });
    expect(opts.map((o) => o.querySelector('[data-prr$=".row.name"]')?.textContent)).toEqual(["alpha", "Beta", "bravo", "charlie"]);
    expect(within(opts[1]!).getByText("git repo")).toBeTruthy();
    expect(within(opts[0]!).queryByText("git repo")).toBeNull();
    // nothing selected: the button names the open folder
    expect(within(dlg).getByRole("button", { name: /Select folder “me”/, hidden: true })).toBeTruthy();
    await user.click(opts[2]!);
    expect(opts[2]!.getAttribute("aria-selected")).toBe("true");
    await user.click(within(dlg).getByRole("button", { name: /Select folder “bravo”/, hidden: true }));
    expect(onChoose).toHaveBeenCalledWith("/home/me/bravo");
    expectAllHooked(dlg);
  });

  it("arrows move, Enter opens, Backspace goes up and selects the folder it came from", async () => {
    const { dlg, user } = setup();
    const list = await within(dlg).findByRole("listbox", { hidden: true });
    await waitFor(() => expect(document.activeElement).toBe(list));
    await user.keyboard("{ArrowDown}{ArrowDown}{ArrowUp}");
    expect(list.getAttribute("aria-activedescendant")).toBe(within(list).getAllByRole("option", { hidden: true })[0]!.id);
    await user.keyboard("{ArrowDown}{Enter}");
    await waitFor(() => expect(dlg.querySelector('[data-prr$=".current"]')?.textContent).toBe("/home/me/Beta"));
    await user.keyboard("{Backspace}");
    const back = await within(dlg).findByRole("option", { name: /Beta/, hidden: true });
    expect(back.getAttribute("aria-selected")).toBe("true");
  });

  it("type-ahead jumps to a name", async () => {
    const { dlg, user } = setup();
    await within(dlg).findByRole("listbox", { hidden: true });
    await user.keyboard("c");
    expect(within(dlg).getByRole("option", { name: /charlie/, hidden: true }).getAttribute("aria-selected")).toBe("true");
  });

  it("filters the list and shows an empty state with a way back", async () => {
    const { dlg, user } = setup();
    await within(dlg).findByRole("listbox", { hidden: true });
    await user.type(within(dlg).getByRole("searchbox", { name: "Filter folders", hidden: true }), "br");
    expect(within(dlg).getAllByRole("option", { hidden: true })).toHaveLength(1);
    await user.type(within(dlg).getByRole("searchbox", { name: "Filter folders", hidden: true }), "zz");
    expect(within(dlg).getByText(/No folder matches/)).toBeTruthy();
    await user.click(within(dlg).getByRole("button", { name: "Clear filter", hidden: true }));
    expect(within(dlg).getAllByRole("option", { hidden: true })).toHaveLength(4);
  });

  it("the hidden toggle asks the server for hidden folders", async () => {
    const { dlg, user } = setup();
    await within(dlg).findByRole("listbox", { hidden: true });
    await user.click(within(dlg).getByRole("checkbox", { name: "Show hidden folders", hidden: true }));
    await waitFor(() => expect(dirsMock).toHaveBeenCalledWith("/home/me", true));
  });

  it("an empty folder says so and can still be selected", async () => {
    const { dlg, user, onChoose } = setup("/home/me/alpha");
    expect(await within(dlg).findByText("No sub folders here")).toBeTruthy();
    await user.click(within(dlg).getByRole("button", { name: /Select folder “alpha”/, hidden: true }));
    expect(onChoose).toHaveBeenCalledWith("/home/me/alpha");
  });

  it("typing a path and pressing Enter goes there; a wrong path shows the error with a way out", async () => {
    const { dlg, user } = setup();
    await within(dlg).findByRole("listbox", { hidden: true });
    await user.click(within(dlg).getByRole("button", { name: "Edit path", hidden: true }));
    const field = within(dlg).getByRole("textbox", { name: "Path", hidden: true });
    await user.clear(field);
    await user.type(field, "/home/me/nope{Enter}");
    const alert = await within(dlg).findByRole("alert", { hidden: true });
    expect(within(alert).getByText("Folder not found")).toBeTruthy();
    expect(within(alert).getByText("/home/me/nope")).toBeTruthy();
    expect((within(dlg).getByRole("button", { name: "Select folder", hidden: true }) as HTMLButtonElement).disabled).toBe(true);
    await user.click(within(alert).getByRole("button", { name: "Go to parent folder", hidden: true }));
    expect(await within(dlg).findByRole("listbox", { hidden: true })).toBeTruthy();
    expect(dlg.querySelector('[data-prr$=".current"]')?.textContent).toBe("/home/me");
  });

  it("Back returns to the previous folder and breadcrumbs jump to a parent", async () => {
    const { dlg, user } = setup();
    await user.dblClick(await within(dlg).findByRole("option", { name: /alpha/, hidden: true }));
    await within(dlg).findByText("No sub folders here");
    await user.click(within(dlg).getByRole("button", { name: "Back", hidden: true }));
    await within(dlg).findByRole("listbox", { hidden: true });
    expect(dlg.querySelector('[data-prr$=".current"]')?.textContent).toBe("/home/me");
    await user.click(within(dlg).getByRole("button", { name: "home", hidden: true }));
    expect(await within(dlg).findByRole("option", { name: /me/, hidden: true })).toBeTruthy();
  });

  it("Cancel and Close both call onClose", async () => {
    const { dlg, user, onClose } = setup();
    await within(dlg).findByRole("listbox", { hidden: true });
    await user.click(within(dlg).getByRole("button", { name: "Cancel", hidden: true }));
    await user.click(within(dlg).getByRole("button", { name: "Close", hidden: true }));
    expect(onClose).toHaveBeenCalledTimes(2);
  });
});
