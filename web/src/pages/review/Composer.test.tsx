import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { expectAllHooked } from "../../test/hooks";
import { Composer, type ComposerProps } from "./Composer";

const NOTE = "_Posted with prr · AI-assisted review_";
afterEach(cleanup);

const q = (prr: string) => document.querySelector<HTMLElement>(`[data-prr="${prr}"]`)!;
const box = () => q("review.composer.input.field") as HTMLTextAreaElement;
const type = (text: string) => fireEvent.change(box(), { target: { value: text } });

function setup(over: Partial<ComposerProps> = {}) {
  const onDraft = vi.fn(async () => {});
  const onPost = vi.fn(async () => {});
  const onCancel = vi.fn();
  const utils = render(<Composer disclosureNote={NOTE} onDraft={onDraft} onPost={onPost} onCancel={onCancel} {...over} />);
  return { onDraft, onPost, onCancel, ...utils };
}

describe("Composer", () => {
  it("shows the disclosure text without its markdown underscores, and every element has a hook", () => {
    setup();
    expect(q("review.composer.disclosure").textContent).toContain("Posted with prr · AI-assisted review");
    expect(q("review.composer.disclosure").textContent).not.toContain("_");
    expectAllHooked(q("review.composer"));
  });

  it("buttons are disabled until there is text; nothing is sent while typing", () => {
    const { onDraft, onPost } = setup();
    expect((q("review.composer.action.draft") as HTMLButtonElement).disabled).toBe(true);
    type("hello");
    expect((q("review.composer.action.draft") as HTMLButtonElement).disabled).toBe(false);
    expect(onDraft).not.toHaveBeenCalled();
    expect(onPost).not.toHaveBeenCalled();
  });

  it("Add to drafts calls onDraft only; Post now calls onPost only", async () => {
    const { onDraft, onPost } = setup();
    type("looks wrong");
    fireEvent.click(q("review.composer.action.draft"));
    await waitFor(() => expect(onDraft).toHaveBeenCalledWith("looks wrong"));
    expect(onPost).not.toHaveBeenCalled();
    fireEvent.click(q("review.composer.action.post"));
    await waitFor(() => expect(onPost).toHaveBeenCalledWith("looks wrong"));
    expect(onDraft).toHaveBeenCalledTimes(1);
  });

  it("Mod+Enter runs the primary action: draft when drafts are offered", async () => {
    const { onDraft, onPost } = setup();
    type("x");
    fireEvent.keyDown(box(), { key: "Enter", ctrlKey: true });
    await waitFor(() => expect(onDraft).toHaveBeenCalledWith("x"));
    fireEvent.keyDown(box(), { key: "Enter", metaKey: true });
    await waitFor(() => expect(onDraft).toHaveBeenCalledTimes(2));
    expect(onPost).not.toHaveBeenCalled();
  });

  it("Mod+Enter posts when there is no draft option (replies, PR comments)", async () => {
    const { onPost } = setup({ onDraft: undefined });
    type("x");
    expect(document.querySelector('[data-prr="review.composer.action.draft"]')).toBeNull();
    fireEvent.keyDown(box(), { key: "Enter", ctrlKey: true });
    await waitFor(() => expect(onPost).toHaveBeenCalledWith("x"));
  });

  it("Mod+Enter on an empty box does nothing", () => {
    const { onDraft } = setup();
    fireEvent.keyDown(box(), { key: "Enter", ctrlKey: true });
    expect(onDraft).not.toHaveBeenCalled();
  });

  it("Esc and Cancel close it", () => {
    const { onCancel } = setup();
    fireEvent.keyDown(box(), { key: "Escape" });
    expect(onCancel).toHaveBeenCalledTimes(1);
    fireEvent.click(q("review.composer.action.cancel"));
    expect(onCancel).toHaveBeenCalledTimes(2);
  });

  it("keeps the text and shows the error when the request fails", async () => {
    const onPost = vi.fn(async () => {
      throw new Error("GitHub answered 403.");
    });
    setup({ onDraft: undefined, onPost });
    type("keep me");
    fireEvent.click(q("review.composer.action.post"));
    await screen.findByText("GitHub answered 403.");
    expect(q("review.composer.error").textContent).toContain("Could not post.");
    expect(box().value).toBe("keep me");
  });

  it("suggestion toggle inserts a block prefilled with the selected lines, and removes it again", () => {
    setup({ suggestionSeed: "const a = 1;" });
    const toggle = q("review.composer.suggest");
    fireEvent.click(toggle);
    expect(box().value).toBe("```suggestion\nconst a = 1;\n```");
    expect(toggle.getAttribute("aria-pressed")).toBe("true");
    fireEvent.click(toggle);
    expect(box().value).toBe("");
  });

  it("can start with the block (key s) and has no toggle without a seed", () => {
    const { unmount } = setup({ suggestionSeed: "a\nb", startWithSuggestion: true });
    expect(box().value).toBe("```suggestion\na\nb\n```");
    unmount();
    setup();
    expect(document.querySelector('[data-prr="review.composer.suggest"]')).toBeNull();
  });
});
