import { useAppState } from "../api/hooks";

const FALLBACK = "No OS keychain is available, so tokens are kept in a protected file in the config folder.";

/** True when tokens live in the file fallback instead of the OS keychain (A7). */
export function useTokensInFile(): boolean {
  return useAppState().data?.secretStore === "file";
}

/**
 * Warning for the file fallback of the secret store (A7). Renders nothing for the keychain.
 * Shows the server's own warning text when it sent one.
 */
export function SecretStoreNotice({ prr }: { prr: string }) {
  const state = useAppState().data;
  if (state?.secretStore !== "file") return null;
  return (
    <div className="banner warn" data-ui="banner" data-tone="warn" role="status" data-prr={prr}>
      <div className="t flex-1 min-w-0" data-prr={`${prr}.text`}>
        <b className="block" data-prr={`${prr}.title`}>Tokens are stored in a file</b>
        <span data-prr={`${prr}.body`}>{state.secretWarning || FALLBACK}</span>
      </div>
    </div>
  );
}
