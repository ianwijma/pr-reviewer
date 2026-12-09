import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { FileContent } from "../generated/FileContent";
import { api } from "./client";
import { fetchFileSides, queryKeys, useFileSides, type FileSidesRequest } from "./hooks";

const content = (path: string, sha: string, over: Partial<FileContent> = {}): FileContent => ({
  path,
  sha,
  text: `${path}@${sha}`,
  binary: false,
  tooLarge: false,
  ...over,
});

const req = (over: Partial<FileSidesRequest> = {}): FileSidesRequest => ({
  path: "src/a.ts",
  status: "modified",
  oldSha: "base000",
  newSha: "head111",
  ...over,
});

const newClient = () => new QueryClient({ defaultOptions: { queries: { retry: false } } });

afterEach(() => vi.restoreAllMocks());

describe("fetchFileSides", () => {
  it("fetches the old side at the base and the new side at the head", async () => {
    const spy = vi.spyOn(api, "fileContent").mockImplementation(async (_k, p, sha) => content(p, sha));
    const sides = await fetchFileSides(newClient(), "k", req());
    expect(sides).toEqual({ oldText: "src/a.ts@base000", newText: "src/a.ts@head111" });
    expect(spy.mock.calls.map((c) => c.slice(1))).toEqual(expect.arrayContaining([["src/a.ts", "base000"], ["src/a.ts", "head111"]]));
  });

  it("reads the old side of a rename under its old path", async () => {
    const spy = vi.spyOn(api, "fileContent").mockImplementation(async (_k, p, sha) => content(p, sha));
    await fetchFileSides(newClient(), "k", req({ path: "src/new.ts", oldPath: "src/old.ts", status: "renamed" }));
    expect(spy).toHaveBeenCalledWith("k", "src/old.ts", "base000");
    expect(spy).toHaveBeenCalledWith("k", "src/new.ts", "head111");
  });

  it("uses the commit of my last review as the old side of the interdiff", async () => {
    const spy = vi.spyOn(api, "fileContent").mockImplementation(async (_k, p, sha) => content(p, sha));
    await fetchFileSides(newClient(), "k", req({ oldSha: "rev222" }));
    expect(spy).toHaveBeenCalledWith("k", "src/a.ts", "rev222");
  });

  it("asks for one side only of an added or a removed file", async () => {
    const spy = vi.spyOn(api, "fileContent").mockImplementation(async (_k, p, sha) => content(p, sha));
    expect(await fetchFileSides(newClient(), "k", req({ status: "added" }))).toEqual({ oldText: null, newText: "src/a.ts@head111" });
    expect(spy).toHaveBeenCalledTimes(1);
    spy.mockClear();
    expect(await fetchFileSides(newClient(), "k", req({ status: "removed" }))).toEqual({ oldText: "src/a.ts@base000", newText: null });
    expect(spy).toHaveBeenCalledTimes(1);
  });

  it.each([
    ["binary", { binary: true, text: undefined }],
    ["too large", { tooLarge: true, text: undefined }],
    ["missing", { text: undefined }],
  ])("rejects when a side is %s, so the caller keeps the patch", async (message, over) => {
    vi.spyOn(api, "fileContent").mockImplementation(async (_k, p, sha) => content(p, sha, over as Partial<FileContent>));
    await expect(fetchFileSides(newClient(), "k", req())).rejects.toThrow(message);
  });

  it("caches a side per commit: a second call does not hit the network", async () => {
    const spy = vi.spyOn(api, "fileContent").mockImplementation(async (_k, p, sha) => content(p, sha));
    const qc = newClient();
    await fetchFileSides(qc, "k", req());
    await fetchFileSides(qc, "k", req());
    expect(spy).toHaveBeenCalledTimes(2);
    expect(qc.getQueryData(queryKeys.fileContent("k", "src/a.ts", "head111"))).toBeDefined();
  });
});

describe("useFileSides", () => {
  const wrap = (qc: QueryClient) => ({ children }: { children: ReactNode }) => <QueryClientProvider client={qc}>{children}</QueryClientProvider>;

  it("does not fetch while disabled, fetches once enabled", async () => {
    const spy = vi.spyOn(api, "fileContent").mockImplementation(async (_k, p, sha) => content(p, sha));
    const qc = newClient();
    const { result, rerender } = renderHook(({ on }) => useFileSides("k", req(), on), { wrapper: wrap(qc), initialProps: { on: false } });
    expect(result.current.fetchStatus).toBe("idle");
    expect(spy).not.toHaveBeenCalled();
    rerender({ on: true });
    await waitFor(() => expect(result.current.data).toEqual({ oldText: "src/a.ts@base000", newText: "src/a.ts@head111" }));
  });

  it("reports an error for an unusable file instead of throwing", async () => {
    vi.spyOn(api, "fileContent").mockImplementation(async (_k, p, sha) => content(p, sha, { binary: true, text: undefined }));
    const { result } = renderHook(() => useFileSides("k", req(), true), { wrapper: wrap(newClient()) });
    await waitFor(() => expect(result.current.isError).toBe(true));
    expect(result.current.data).toBeUndefined();
  });

  it("does nothing without a file", () => {
    const spy = vi.spyOn(api, "fileContent");
    const { result } = renderHook(() => useFileSides("k", undefined, true), { wrapper: wrap(newClient()) });
    expect(result.current.fetchStatus).toBe("idle");
    expect(spy).not.toHaveBeenCalled();
  });
});
