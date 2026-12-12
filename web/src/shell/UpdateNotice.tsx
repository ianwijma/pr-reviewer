import { useEffect, useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useRestartUpdate, useUpdate, useUpdateAction } from "../api/update";

const P = "app.banners.update";
/** After "Restart now": how long the page waits for the new prr before it says what to do. */
export const RESTART_WAIT_MS = 30_000;
const RESTART_POLL_MS = 1_000;

/**
 * Update notice (decisions 196 to 198), next to the other banners.
 * - A newer release: "prr X is available" with Install, Skip this version and Later (Later asks again at the next start).
 * - After Install: "prr X is installed" with Restart now and Later.
 * - After Restart now: "Restarting prr" until the new process answers on the same address; the session cookie stays valid.
 * Nothing is shown while there is nothing to say, and an update that cannot be installed here shows why instead of Install.
 */
export function UpdateNotice() {
  const qc = useQueryClient();
  const [restartFrom, setRestartFrom] = useState<string | null>(null);
  const [gaveUp, setGaveUp] = useState(false);
  const view = useUpdate(restartFrom ? RESTART_POLL_MS : undefined);
  const install = useUpdateAction("install");
  const skip = useUpdateAction("skip");
  const later = useUpdateAction("later");
  const restart = useRestartUpdate();
  const data = view.data;
  const started = useRef(0);

  // The new process answers with its own version: the restart is over, and everything on the page is read again.
  useEffect(() => {
    if (restartFrom && data?.current && data.current !== restartFrom) {
      setRestartFrom(null);
      void qc.invalidateQueries();
    }
  }, [data?.current, restartFrom, qc]);
  useEffect(() => {
    if (!restartFrom) return undefined;
    const t = window.setTimeout(() => setGaveUp(true), RESTART_WAIT_MS - (Date.now() - started.current));
    return () => window.clearTimeout(t);
  }, [restartFrom]);

  const btn = "btn sm";
  const primary = "btn sm primary";
  const shell = (children: React.ReactNode, role: "status" | "alert" = "status") => (
    <div className="banner info" data-ui="banner" data-tone="info" data-kind="update" role={role} data-prr={P}>
      {children}
    </div>
  );

  if (restartFrom) {
    return shell(
      <div className="t flex-1 min-w-0" data-prr={`${P}.text`}>
        <b className="block" data-prr={`${P}.title`}>{gaveUp ? "prr did not come back" : "Restarting prr"}</b>
        <span data-prr={`${P}.body`}>
          {gaveUp ? "Run `prr` in a terminal to start the new version, then reload this page." : "This tab reconnects on its own. Your session stays signed in."}
        </span>
      </div>,
      gaveUp ? "alert" : "status",
    );
  }

  if (data?.installed) {
    const failed = restart.isError;
    return shell(
      <>
        <div className="t flex-1 min-w-0" data-prr={`${P}.text`}>
          <b className="block" data-prr={`${P}.title`}>prr {data.installed} is installed</b>
          <span data-prr={`${P}.body`}>
            {failed
              ? `Could not restart: ${restart.error instanceof Error ? restart.error.message : "unknown error"}. Run prr stop, then prr.`
              : "Restart prr to use it. Your database was backed up first."}
          </span>
        </div>
        <div className="acts flex items-center gap-2 flex-none" data-prr={`${P}.actions`}>
          <button
            type="button"
            className={primary}
            data-ui="button"
            data-variant="primary"
            data-size="sm"
            disabled={restart.isPending}
            onClick={() => {
              started.current = Date.now();
              setGaveUp(false);
              restart.mutate(undefined, { onSuccess: () => setRestartFrom(data.current) });
            }}
            data-prr={`${P}.actions.restart`}
          >
            Restart now
          </button>
          <button
            type="button"
            className={btn}
            data-ui="button"
            data-size="sm"
            disabled={later.isPending || restart.isPending}
            onClick={() => later.mutate()}
            data-prr={`${P}.actions.later`}
          >
            Later
          </button>
        </div>
      </>,
      failed ? "alert" : "status",
    );
  }

  const a = data?.available;
  if (!a) return null;
  const busy = install.isPending || skip.isPending || later.isPending;
  const error = install.error ?? skip.error ?? later.error;
  return shell(
    <>
      <div className="t flex-1 min-w-0" data-prr={`${P}.text`}>
        <b className="block" data-prr={`${P}.title`}>prr {a.version} is available{a.prerelease ? " (pre-release)" : ""}</b>
        <span data-prr={`${P}.body`}>
          {error
            ? `Could not update: ${error instanceof Error ? error.message : "unknown error"}`
            : !data.canInstall && data.reason
              ? data.reason
              : `You have ${data.current}. Your database is backed up before the update. `}
          {!error && data.canInstall && (
            // The banner's own text colour: a theme's link colour is not made for the info background.
            <a href={a.notesUrl} target="_blank" rel="noreferrer" style={{ color: "inherit", textDecoration: "underline" }} data-prr={`${P}.notes`}>
              Release notes
            </a>
          )}
        </span>
      </div>
      <div className="acts flex items-center gap-2 flex-none" data-prr={`${P}.actions`}>
        {data.canInstall && (
          <button
            type="button"
            className={primary}
            data-ui="button"
            data-variant="primary"
            data-size="sm"
            disabled={busy}
            onClick={() => install.mutate()}
            data-prr={`${P}.actions.install`}
          >
            {install.isPending ? "Installing…" : "Install"}
          </button>
        )}
        <button type="button" className={btn} data-ui="button" data-size="sm" disabled={busy} onClick={() => skip.mutate()} data-prr={`${P}.actions.skip`}>
          Skip this version
        </button>
        <button type="button" className={btn} data-ui="button" data-size="sm" disabled={busy} onClick={() => later.mutate()} data-prr={`${P}.actions.later`}>
          Later
        </button>
      </div>
    </>,
    error ? "alert" : "status",
  );
}
