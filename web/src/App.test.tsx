import { cleanup, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { renderApp } from "./test/harness";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("App", () => {
  it("renders the shell with the app hooks", async () => {
    renderApp({ path: "/inbox" });
    expect(await screen.findByText("Inbox", { selector: "[data-prr='inbox.placeholder']" })).toBeInTheDocument();
    expect(document.querySelector('[data-prr="app.shell"]')).toHaveAttribute("data-screen", "inbox");
  });
});
