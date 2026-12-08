import { QueryClient } from "@tanstack/react-query";
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen } from "@testing-library/react";
import { App } from "./App";
import { makeRouter } from "./router";

describe("App", () => {
  it("renders the root placeholder on /", async () => {
    const router = makeRouter(createMemoryHistory({ initialEntries: ["/"] }));
    render(<App router={router} queryClient={new QueryClient()} />);
    const root = await screen.findByText("prr");
    expect(root).toHaveAttribute("data-prr", "app.root");
  });
});
