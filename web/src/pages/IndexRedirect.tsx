import { Navigate } from "@tanstack/react-router";
import { useAppState } from "../api/hooks";

/** `/`: connect when no account is stored, inbox otherwise. */
export function IndexRedirect() {
  const state = useAppState();
  if (state.isPending) return null;
  if (state.isError) {
    return (
      <div className="m-2" data-ui="notice" data-tone="bad" data-prr="app.error">
        <b data-prr="app.error.title">Could not reach prr.</b> {state.error.message}
      </div>
    );
  }
  return <Navigate to={state.data.accounts.length === 0 ? "/connect" : "/inbox"} replace />;
}
