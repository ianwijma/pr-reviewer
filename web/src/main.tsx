import { QueryClient } from "@tanstack/react-query";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import "./index.css";
import { makeRouter } from "./router";
import { keepThemeLast } from "./theme/switch";

keepThemeLast();

const root = document.getElementById("root");
if (!root) throw new Error("#root missing");

createRoot(root).render(
  <StrictMode>
    <App router={makeRouter()} queryClient={new QueryClient()} />
  </StrictMode>,
);
