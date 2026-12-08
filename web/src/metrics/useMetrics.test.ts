import { describe, expect, it } from "vitest";
import type { MetricEventIn } from "../generated/MetricEventIn";
import { MetricsSession } from "./useMetrics";

function setup(active = true) {
  let t = Date.parse("2026-01-01T00:00:00Z");
  let on = active;
  const sent: { events: MetricEventIn[]; keepalive: boolean }[] = [];
  const s = new MetricsSession(
    "github:github.com/a/b#1",
    (events, keepalive) => sent.push({ events, keepalive }),
    () => t,
    () => on,
  );
  return {
    s,
    sent,
    advance: (ms: number) => (t += ms),
    setActive: (v: boolean) => {
      on = v;
      s.update();
    },
  };
}

describe("MetricsSession", () => {
  it("sends open on start", () => {
    const { s, sent } = setup();
    s.start();
    expect(sent).toHaveLength(1);
    expect(sent[0]?.events.map((e) => e.kind)).toEqual(["open"]);
    expect(sent[0]?.events[0]?.prKey).toBe("github:github.com/a/b#1");
  });

  it("flushes visible time only", () => {
    const { s, sent, advance, setActive } = setup();
    s.start();
    advance(5000);
    setActive(false);
    advance(30_000);
    setActive(true);
    advance(2000);
    s.flush();
    const focus = sent.flatMap((x) => x.events).find((e) => e.kind === "focus");
    expect(focus?.visibleMs).toBe(7000);
  });

  it("sends nothing when no time was visible", () => {
    const { s, sent, advance } = setup(false);
    s.start();
    advance(10_000);
    s.flush();
    expect(sent.flatMap((x) => x.events).map((e) => e.kind)).toEqual(["open"]);
  });

  it("fileView carries the path, and stop flushes with keepalive", () => {
    const { s, sent, advance } = setup();
    s.start();
    s.fileView("src/a.ts");
    advance(1500);
    s.stop();
    const all = sent.flatMap((x) => x.events);
    expect(all.find((e) => e.kind === "fileView")?.path).toBe("src/a.ts");
    expect(sent[sent.length - 1]?.keepalive).toBe(true);
    expect(all.find((e) => e.kind === "focus")?.visibleMs).toBe(1500);
  });

  it("resets the counter after a flush", () => {
    const { s, sent, advance } = setup();
    s.start();
    advance(1000);
    s.flush();
    advance(2000);
    s.flush();
    const focus = sent.flatMap((x) => x.events).filter((e) => e.kind === "focus");
    expect(focus.map((e) => e.visibleMs)).toEqual([1000, 2000]);
  });
});
