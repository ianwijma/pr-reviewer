import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type { UpdateSettings } from "../generated/UpdateSettings";
import type { UpdateView } from "../generated/UpdateView";
import type { Settings } from "../generated/Settings";
import { request } from "./client";
import { queryKeys, useSaveSettings, useSettings } from "./hooks";

/** Update notice (decisions 196 to 198): what to offer, install, skip, later, restart. */
export const updateApi = {
  view: () => request<UpdateView>("GET", "/api/update"),
  install: () => request<UpdateView>("POST", "/api/update/install"),
  skip: () => request<UpdateView>("POST", "/api/update/skip"),
  later: () => request<UpdateView>("POST", "/api/update/later"),
  restart: () => request<{ ok: boolean }>("POST", "/api/update/restart"),
};

export const updateKey = ["update"] as const;

/** Looked at again every 30 s: the check at start runs in the background and may finish after the page loaded. */
export const UPDATE_POLL_MS = 30_000;

export const useUpdate = (pollMs: number | false = UPDATE_POLL_MS) =>
  useQuery({ queryKey: updateKey, queryFn: updateApi.view, retry: false, refetchInterval: pollMs });

/** Install, Skip this version and Later: each answers with the new view of the notice. */
export function useUpdateAction(action: "install" | "skip" | "later") {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: updateApi[action],
    onSuccess: (view) => {
      qc.setQueryData(updateKey, view);
      // Skipping is stored in the settings.
      if (action === "skip") void qc.invalidateQueries({ queryKey: queryKeys.settings });
    },
  });
}

export const useRestartUpdate = () => useMutation({ mutationFn: updateApi.restart });

/** `settings.update` and a saver for its switch; the rest of the settings is saved as loaded. */
export function useUpdateSettings() {
  const settings = useSettings();
  const save = useSaveSettings();
  const qc = useQueryClient();
  const { mutate } = save;
  const setCheck = (check: boolean) => {
    const cur = qc.getQueryData<Settings>(queryKeys.settings);
    if (!cur?.update) return;
    const update: UpdateSettings = { ...cur.update, check };
    const merged: Settings = { ...cur, update };
    qc.setQueryData(queryKeys.settings, merged);
    mutate(merged, {
      onSuccess: () => void qc.invalidateQueries({ queryKey: updateKey }),
      onError: () => void qc.invalidateQueries({ queryKey: queryKeys.settings }),
    });
  };
  return { update: settings.data?.update, setCheck, saving: save.isPending, error: save.error };
}
