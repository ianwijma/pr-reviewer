import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type { AddWatchedPersonInput } from "../generated/AddWatchedPersonInput";
import type { NewWatchedGroupInput } from "../generated/NewWatchedGroupInput";
import type { PatchWatchedGroupInput } from "../generated/PatchWatchedGroupInput";
import type { PersonCandidatesReply } from "../generated/PersonCandidatesReply";
import type { WatchedGroup } from "../generated/WatchedGroup";
import type { WatchedGroupsReply } from "../generated/WatchedGroupsReply";
import type { WatchedPerson } from "../generated/WatchedPerson";
import { request } from "./client";
import { queryKeys } from "./hooks";

/** Watched people (M6b, decisions 152-168): groups per forge account and their people. */

export const peopleKey = ["people-groups"] as const;

const base = "/api/people";

export const getGroups = () => request<WatchedGroupsReply>("GET", `${base}/groups`);
export const createGroup = (input: NewWatchedGroupInput) => request<WatchedGroup>("POST", `${base}/groups`, input);
export const patchGroup = (id: number, input: PatchWatchedGroupInput) =>
  request<WatchedGroup>("PATCH", `${base}/groups/${id}`, input);
export const deleteGroup = (id: number) => request<void>("DELETE", `${base}/groups/${id}`);
export const addPerson = (groupId: number, input: AddWatchedPersonInput) =>
  request<WatchedPerson>("POST", `${base}/groups/${groupId}/people`, input);
export const removePerson = (groupId: number, personId: number) =>
  request<void>("DELETE", `${base}/groups/${groupId}/people/${personId}`);
export const bitbucketMembers = (accountId: number, workspace: string, q: string) =>
  request<PersonCandidatesReply>(
    "GET",
    `${base}/bitbucket/members?accountId=${accountId}&workspace=${encodeURIComponent(workspace)}&q=${encodeURIComponent(q)}`,
  );

export const useWatchedGroups = () =>
  useQuery({ queryKey: peopleKey, queryFn: getGroups, select: (r) => r.groups });

/** Groups, people and the inbox (People section, chips) all change together. */
function useRefresh() {
  const qc = useQueryClient();
  return () => {
    void qc.invalidateQueries({ queryKey: peopleKey });
    void qc.invalidateQueries({ queryKey: queryKeys.inbox });
  };
}

export function useCreateGroup() {
  const refresh = useRefresh();
  return useMutation({ mutationFn: createGroup, onSuccess: refresh });
}

export function usePatchGroup() {
  const refresh = useRefresh();
  return useMutation({
    mutationFn: ({ id, ...patch }: { id: number } & PatchWatchedGroupInput) => patchGroup(id, patch),
    onSuccess: refresh,
  });
}

export function useDeleteGroup() {
  const refresh = useRefresh();
  return useMutation({ mutationFn: deleteGroup, onSuccess: refresh });
}

export function useAddPerson() {
  const refresh = useRefresh();
  return useMutation({
    mutationFn: ({ groupId, ...input }: { groupId: number } & AddWatchedPersonInput) => addPerson(groupId, input),
    onSuccess: refresh,
  });
}

export function useRemovePerson() {
  const refresh = useRefresh();
  return useMutation({
    mutationFn: ({ groupId, personId }: { groupId: number; personId: number }) => removePerson(groupId, personId),
    onSuccess: refresh,
  });
}

/** Member search of one Bitbucket workspace; waits until a workspace is chosen. */
export const useBitbucketMembers = (accountId: number, workspace: string, q: string) =>
  useQuery({
    queryKey: ["people-members", accountId, workspace, q] as const,
    queryFn: () => bitbucketMembers(accountId, workspace, q),
    enabled: workspace !== "",
    select: (r) => r.members,
    retry: false,
  });
