/**
 * Local metric events (B17, decision 21: no telemetry, nothing leaves the machine).
 * `open` when the review screen opens, `focus` with `visibleMs` (time the tab was visible and the window
 * focused; flushed on hide, on leave and every 60 s), `fileView` when a file is marked viewed.
 * Events are batched and posted with `fetch(keepalive)`; failures are ignored (metrics never block review).
 */
import { useEffect, useRef } from "react";
import { api } from "../api/client";
import type { MetricEventIn } from "../generated/MetricEventIn";

export const FLUSH_EVERY_MS = 60_000;

export type SendEvents = (events: MetricEventIn[], keepalive: boolean) => void;

export class MetricsSession {
  private queue: MetricEventIn[] = [];
  private accumulated = 0;
  private activeSince: number | null = null;

  constructor(
    private readonly prKey: string,
    private readonly send: SendEvents,
    private readonly now: () => number = () => Date.now(),
    private readonly isActive: () => boolean = () => document.visibilityState === "visible" && document.hasFocus(),
  ) {}

  private event(e: Omit<MetricEventIn, "prKey" | "at">) {
    this.queue.push({ prKey: this.prKey, at: new Date(this.now()).toISOString(), ...e });
  }

  start() {
    this.event({ kind: "open" });
    this.update();
    this.post(false);
  }

  /** Visibility or focus changed: start or stop counting visible time. */
  update() {
    const active = this.isActive();
    if (active && this.activeSince === null) this.activeSince = this.now();
    if (!active && this.activeSince !== null) {
      this.accumulated += this.now() - this.activeSince;
      this.activeSince = null;
    }
  }

  fileView(path: string) {
    this.event({ kind: "fileView", path });
    this.post(false);
  }

  flush(keepalive = false) {
    this.update();
    let total = this.accumulated;
    if (this.activeSince !== null) {
      total += this.now() - this.activeSince;
      this.activeSince = this.now();
    }
    this.accumulated = 0;
    if (total > 0) this.event({ kind: "focus", visibleMs: Math.round(total) });
    this.post(keepalive);
  }

  stop() {
    this.flush(true);
  }

  private post(keepalive: boolean) {
    if (this.queue.length === 0) return;
    const events = this.queue.splice(0, 100);
    this.send(events, keepalive);
    if (this.queue.length) this.post(keepalive);
  }
}

const send: SendEvents = (events, keepalive) => {
  void api.postMetrics(events, keepalive).catch(() => {});
};

/** Records the metrics of one open PR. `fileView(path)` is stable. */
export function useMetrics(prKey: string): { fileView: (path: string) => void } {
  const session = useRef<MetricsSession | null>(null);
  const fileView = useRef((path: string) => session.current?.fileView(path)).current;

  useEffect(() => {
    const s = new MetricsSession(prKey, send);
    session.current = s;
    s.start();
    const onVisibility = () => {
      s.update();
      if (document.visibilityState === "hidden") s.flush(true);
    };
    const onFocusChange = () => s.update();
    const onHide = () => s.flush(true);
    const timer = setInterval(() => s.flush(), FLUSH_EVERY_MS);
    document.addEventListener("visibilitychange", onVisibility);
    window.addEventListener("focus", onFocusChange);
    window.addEventListener("blur", onFocusChange);
    window.addEventListener("pagehide", onHide);
    return () => {
      clearInterval(timer);
      document.removeEventListener("visibilitychange", onVisibility);
      window.removeEventListener("focus", onFocusChange);
      window.removeEventListener("blur", onFocusChange);
      window.removeEventListener("pagehide", onHide);
      s.stop();
      session.current = null;
    };
  }, [prKey]);

  return { fileView };
}
