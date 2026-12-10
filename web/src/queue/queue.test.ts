import { beforeEach, describe, expect, it } from "vitest";
import { loadQueue, prefetchKeys, queuePosition, saveQueue } from "./queue";

const q = { keys: ["a", "b", "c", "d"], label: "Review requested" };

describe("queue store", () => {
  beforeEach(() => sessionStorage.clear());

  it("round-trips through sessionStorage", () => {
    saveQueue(q);
    expect(loadQueue()).toEqual(q);
  });
  it("ignores garbage", () => {
    sessionStorage.setItem("prr.queue", "{nope");
    expect(loadQueue()).toBeNull();
    sessionStorage.setItem("prr.queue", JSON.stringify({ keys: [1] }));
    expect(loadQueue()).toBeNull();
  });
  it("position, neighbours and ends", () => {
    expect(queuePosition(q, "b")).toMatchObject({ index: 2, total: 4, prev: "a", next: "c" });
    expect(queuePosition(q, "a")?.prev).toBeNull();
    expect(queuePosition(q, "d")?.next).toBeNull();
  });
  it("no entry for the PR means no position", () => {
    expect(queuePosition(q, "zzz")).toBeNull();
    expect(queuePosition(null, "a")).toBeNull();
  });
  it("prefetches the next two keys", () => {
    expect(prefetchKeys(q, "a")).toEqual(["b", "c"]);
    expect(prefetchKeys(q, "c")).toEqual(["d"]);
    expect(prefetchKeys(q, "zzz")).toEqual([]);
  });
});
