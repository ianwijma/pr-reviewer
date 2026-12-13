import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { FindingAnnotation } from "../../diff/FindingAnnotation";
import type { Draft } from "../../generated/Draft";
import type { SecretHit } from "../../generated/SecretHit";
import type { SummaryReply } from "../../generated/SummaryReply";
import { shortcuts } from "../../keys/registry";
import { expectAllHooked } from "../../test/hooks";
import { DraftOutdatedNote } from "./FindingCard";
import { finding, KEY } from "./findingsTestkit";
import { IntentCard, SummaryCard } from "./OverviewTab";
import { SecretsWarning } from "./SecretsWarning";
import type { FindingActions } from "./useFindingActions";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

/** Answers GET requests by the end of the URL. */
function stub(routes: Record<string, unknown>) {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => {
      const hit = Object.entries(routes).find(([suffix]) => url.endsWith(suffix));
      return new Response(JSON.stringify(hit?.[1] ?? null), { status: hit ? 200 : 404 });
    }),
  );
}

const withQuery = (node: ReactNode) => {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(<QueryClientProvider client={qc}>{node}</QueryClientProvider>);
};

const actions = (over: Partial<FindingActions> = {}): FindingActions => ({
  warnId: null,
  busyId: null,
  error: null,
  menu: null,
  editDraftId: null,
  accept: vi.fn(),
  edit: vi.fn(),
  confirmWarn: vi.fn(),
  cancelWarn: vi.fn(),
  dismiss: vi.fn(),
  reopen: vi.fn(),
  openMenu: vi.fn(),
  closeMenu: vi.fn(),
  clearEdit: vi.fn(),
  ask: vi.fn(),
  ...over,
});

describe("FindingAnnotation", () => {
  it("is an AI inline comment with the AI tag, severity, title, body and evidence", () => {
    const f = finding({ title: "Token never expires", body: "The **token** lives forever.", evidence: "ttl = None" });
    const { container } = render(<FindingAnnotation f={f} actions={actions()} />);
    const root = container.querySelector<HTMLElement>('[data-prr="review.viewer.ai-comment"]')!;
    expect(root).toHaveClass("inl", "ai");
    expect(root).toHaveAttribute("data-author", "ai");
    expect(root).toHaveAttribute("data-placement", "line");
    expect(within(root).getByText("AI")).toBeInTheDocument();
    expect(within(root).getByText("High")).toBeInTheDocument();
    expect(within(root).getByText("Token never expires")).toBeInTheDocument();
    expect(within(root).getByText("token").tagName).toBe("STRONG");
    expect(within(root).getByText("ttl = None")).toBeInTheDocument();
    expect(within(root).queryByText("not in diff")).not.toBeInTheDocument();
    expectAllHooked(container);
  });

  it("at the top of a file it spells out the location and the not-in-diff and file marks", () => {
    const outside = finding({ inDiff: false, startLine: 200, endLine: 201, path: "src/other.rs" });
    const whole = finding({ id: 2, anchor: "file", startLine: undefined, endLine: undefined, path: "src/other.rs" });
    const { container } = render(
      <>
        <FindingAnnotation f={outside} actions={actions()} placement="top" />
        <FindingAnnotation f={whole} actions={actions()} placement="top" />
      </>,
    );
    const [a, b] = Array.from(container.querySelectorAll<HTMLElement>('[data-prr="review.viewer.ai-comment"]')) as [HTMLElement, HTMLElement];
    expect(a).toHaveAttribute("data-placement", "top");
    expect(within(a).getByText("src/other.rs:200-201")).toBeInTheDocument();
    expect(within(a).getByText("not in diff")).toBeInTheDocument();
    expect(within(b).getByText("file")).toBeInTheDocument();
    expect(within(b).getByText("src/other.rs")).toBeInTheDocument();
    expectAllHooked(container);
  });

  it("Accept to draft, Edit and Ask call the actions; Dismiss opens its menu", () => {
    const a = actions();
    const onAsk = vi.fn();
    const f = finding();
    render(<FindingAnnotation f={f} actions={a} onAsk={onAsk} />);
    fireEvent.click(screen.getByRole("button", { name: /^Accept to draft/ }));
    expect(a.accept).toHaveBeenCalledWith(f);
    fireEvent.click(screen.getByRole("button", { name: /^Edit/ }));
    expect(a.edit).toHaveBeenCalledWith(f);
    fireEvent.click(screen.getByRole("button", { name: /^Ask/ }));
    expect(a.ask).toHaveBeenCalledWith(f);
    fireEvent.click(screen.getByRole("button", { name: /^Dismiss/ }));
    expect(a.openMenu).toHaveBeenCalledWith(f, "diff");
  });

  it("an outdated finding waiting for confirmation shows the warning", () => {
    const a = actions({ warnId: 1 });
    const f = finding({ outdated: true });
    render(<FindingAnnotation f={f} actions={a} />);
    expect(screen.getByText(/The code changed since this finding; the line may have moved/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Accept anyway" }));
    expect(a.confirmWarn).toHaveBeenCalledWith(f);
  });
});

describe("finding keys", () => {
  it("] [ Enter d e Shift+. are live review shortcuts", () => {
    const live = (id: string) => shortcuts.find((s) => s.id === id);
    expect(["review.finding-next", "review.finding-prev", "review.accept", "review.dismiss", "review.edit", "review.ask"].map((id) => [id, live(id)?.later ?? false, live(id)?.scope])).toEqual(
      ["review.finding-next", "review.finding-prev", "review.accept", "review.dismiss", "review.edit", "review.ask"].map((id) => [id, false, "review"]),
    );
    expect(["]", "[", "Enter", "d", "e", "Shift+."].every((k) => shortcuts.some((s) => s.scope === "review" && s.keys === k && !s.later))).toBe(true);
  });
});

describe("SummaryCard (Overview)", () => {
  const reply = (over: Partial<SummaryReply> = {}): SummaryReply => ({
    summary: "Adds a rotating token store.\n\n- Login moves to it",
    run: {
      id: 1,
      prKey: KEY,
      headSha: "abc",
      engine: "claude-code",
      kind: "review",
      priority: 0,
      state: "done",
      queuedAt: "2026-12-10T11:00:00Z",
      finishedAt: "2026-12-10T11:50:00Z",
      usage: {},
    } as unknown as NonNullable<SummaryReply["run"]>,
    concerns: ["Token rotation has no expiry test", "Cookie helpers renamed without a shim"],
    concernFiles: [],
    outdated: false,
    ...over,
  });
  const now = Date.parse("2026-12-10T12:00:00Z");

  it("shows the summary of the latest review with its engine", async () => {
    stub({ "/summary": reply() });
    const { container } = withQuery(<SummaryCard prKey={KEY} now={now} />);
    expect(await screen.findByText("Adds a rotating token store.")).toBeInTheDocument();
    expect(screen.getByText("Login moves to it")).toBeInTheDocument();
    expect(screen.getByText(/Claude Code/)).toBeInTheDocument();
    expect(screen.queryByText("outdated")).not.toBeInTheDocument();
    const items = within(screen.getByLabelText("Main concerns")).getAllByRole("listitem").map((li) => li.textContent);
    expect(items).toEqual(["1Token rotation has no expiry test", "2Cookie helpers renamed without a shim"]);
    expectAllHooked(container);
  });

  it("counts the files of the concern's tree group, not the paths the AI listed", async () => {
    stub({ "/summary": reply({ concernFiles: [["a.ts", "gone.ts", "b.ts"], ["c.ts"]] }) });
    withQuery(<SummaryCard prKey={KEY} now={now} onOpenConcern={() => {}} concernCounts={[2, 1]} />);
    expect(await screen.findByText("2 files →")).toBeInTheDocument();
    expect(screen.getByText("1 file →")).toBeInTheDocument();
    expect(screen.queryByText("3 files →")).not.toBeInTheDocument();
  });

  it("shows no numbered list for an old summary without concerns", async () => {
    stub({ "/summary": reply({ concerns: [] }) });
    withQuery(<SummaryCard prKey={KEY} now={now} />);
    expect(await screen.findByText("Adds a rotating token store.")).toBeInTheDocument();
    expect(screen.queryByLabelText("Main concerns")).not.toBeInTheDocument();
  });

  it("marks a summary of an older head as outdated", async () => {
    stub({ "/summary": reply({ outdated: true }) });
    withQuery(<SummaryCard prKey={KEY} now={now} />);
    expect(await screen.findByText("outdated")).toBeInTheDocument();
    expect(screen.getByText("Adds a rotating token store.")).toBeInTheDocument();
  });

  it("shows a placeholder until a review is done", async () => {
    stub({ "/summary": reply({ summary: null, run: null }) });
    withQuery(<SummaryCard prKey={KEY} now={now} />);
    expect(await screen.findByText(/No AI review yet/)).toBeInTheDocument();
    expect(screen.queryByText("outdated")).not.toBeInTheDocument();
  });

  it("IntentCard shows the verdict and note, and is hidden without an intent", async () => {
    stub({ "/summary": reply({ intent: { verdict: "more", note: "Also removes the sliding window." } }) });
    const { container } = withQuery(<IntentCard prKey={KEY} />);
    expect(await screen.findByText("Does more than described")).toBeInTheDocument();
    expect(screen.getByText("Also removes the sliding window.")).toBeInTheDocument();
    expectAllHooked(container);
  });

  it("IntentCard renders nothing for an old summary", async () => {
    stub({ "/summary": reply() });
    const { container } = withQuery(<IntentCard prKey={KEY} />);
    await new Promise((r) => setTimeout(r, 20));
    expect(container.querySelector('[data-prr="review.overview.intent"]')).toBeNull();
  });
});

describe("SecretsWarning", () => {
  it("warns with file and line, never a value", async () => {
    const hits: SecretHit[] = [
      { path: "config/aws.yml", line: 4, kind: "AWS access key" },
      { path: "deploy/key.pem", line: 1, kind: "private key" },
    ];
    stub({ "/secrets": hits });
    const { container } = withQuery(<SecretsWarning prKey={KEY} />);
    expect(await screen.findByText("This PR seems to contain committed credentials")).toBeInTheDocument();
    expect(screen.getByRole("alert")).toHaveTextContent("config/aws.yml:4");
    expect(screen.getByRole("alert")).toHaveTextContent("deploy/key.pem:1");
    expect(screen.getByText(/masked before the AI sees them/)).toBeInTheDocument();
    expectAllHooked(container);
  });

  it("renders nothing without hits", async () => {
    stub({ "/secrets": [] });
    const { container } = withQuery(<SecretsWarning prKey={KEY} />);
    await new Promise((r) => setTimeout(r, 20));
    expect(container).toBeEmptyDOMElement();
  });
});

describe("DraftOutdatedNote", () => {
  const draft = (over: Partial<Draft> = {}): Draft =>
    ({ id: 9, prKey: KEY, subject: "line", path: "a.ts", body: "b", origin: "ai", findingId: "3", headSha: "h", state: "local", createdAt: "", updatedAt: "", stale: false, ...over }) as Draft;

  it("warns on the draft of an outdated finding", async () => {
    stub({ "/findings": [finding({ id: 3, outdated: true })] });
    withQuery(<DraftOutdatedNote prKey={KEY} draft={draft()} prr="t.note" />);
    expect(await screen.findByText(/The code changed since this finding; the line may have moved/)).toBeInTheDocument();
  });

  it("stays quiet for a current finding or a draft of mine", async () => {
    stub({ "/findings": [finding({ id: 3, outdated: false })] });
    withQuery(
      <>
        <DraftOutdatedNote prKey={KEY} draft={draft()} prr="t.note" />
        <DraftOutdatedNote prKey={KEY} draft={draft({ origin: "human", findingId: undefined })} prr="t.note" />
      </>,
    );
    await new Promise((r) => setTimeout(r, 20));
    expect(screen.queryByText(/the line may have moved/)).not.toBeInTheDocument();
  });
});
