// How the business works: at its places, remote or a virtual office, or a mix
// (#443, decision 0056, mockup boards 53 to 55). One setting for the whole
// business; each job is at its place or remote with a state and time zone.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { WorkStyleKey, type JobView } from "../bindings/organization/organization";

/** US states, DC and Puerto Rico: code, name and their usual time zone (the canister keeps the same list). */
export const STATES: readonly (readonly [string, string, string])[] = [
  ["AL", "Alabama", "America/Chicago"],
  ["AK", "Alaska", "America/Anchorage"],
  ["AZ", "Arizona", "America/Phoenix"],
  ["AR", "Arkansas", "America/Chicago"],
  ["CA", "California", "America/Los_Angeles"],
  ["CO", "Colorado", "America/Denver"],
  ["CT", "Connecticut", "America/New_York"],
  ["DE", "Delaware", "America/New_York"],
  ["DC", "District of Columbia", "America/New_York"],
  ["FL", "Florida", "America/New_York"],
  ["GA", "Georgia", "America/New_York"],
  ["HI", "Hawaii", "Pacific/Honolulu"],
  ["ID", "Idaho", "America/Boise"],
  ["IL", "Illinois", "America/Chicago"],
  ["IN", "Indiana", "America/Indiana/Indianapolis"],
  ["IA", "Iowa", "America/Chicago"],
  ["KS", "Kansas", "America/Chicago"],
  ["KY", "Kentucky", "America/Kentucky/Louisville"],
  ["LA", "Louisiana", "America/Chicago"],
  ["ME", "Maine", "America/New_York"],
  ["MD", "Maryland", "America/New_York"],
  ["MA", "Massachusetts", "America/New_York"],
  ["MI", "Michigan", "America/Detroit"],
  ["MN", "Minnesota", "America/Chicago"],
  ["MS", "Mississippi", "America/Chicago"],
  ["MO", "Missouri", "America/Chicago"],
  ["MT", "Montana", "America/Denver"],
  ["NE", "Nebraska", "America/Chicago"],
  ["NV", "Nevada", "America/Los_Angeles"],
  ["NH", "New Hampshire", "America/New_York"],
  ["NJ", "New Jersey", "America/New_York"],
  ["NM", "New Mexico", "America/Denver"],
  ["NY", "New York", "America/New_York"],
  ["NC", "North Carolina", "America/New_York"],
  ["ND", "North Dakota", "America/Chicago"],
  ["OH", "Ohio", "America/New_York"],
  ["OK", "Oklahoma", "America/Chicago"],
  ["OR", "Oregon", "America/Los_Angeles"],
  ["PA", "Pennsylvania", "America/New_York"],
  ["PR", "Puerto Rico", "America/Puerto_Rico"],
  ["RI", "Rhode Island", "America/New_York"],
  ["SC", "South Carolina", "America/New_York"],
  ["SD", "South Dakota", "America/Chicago"],
  ["TN", "Tennessee", "America/Chicago"],
  ["TX", "Texas", "America/Chicago"],
  ["UT", "Utah", "America/Denver"],
  ["VT", "Vermont", "America/New_York"],
  ["VA", "Virginia", "America/New_York"],
  ["WA", "Washington", "America/Los_Angeles"],
  ["WV", "West Virginia", "America/New_York"],
  ["WI", "Wisconsin", "America/Chicago"],
  ["WY", "Wyoming", "America/Denver"],
];

/** The US time zones a remote job can use, with plain names. */
export const ZONES: readonly (readonly [string, string])[] = [
  ["America/New_York", "Eastern (New York)"],
  ["America/Detroit", "Eastern (Detroit)"],
  ["America/Indiana/Indianapolis", "Eastern (Indianapolis)"],
  ["America/Kentucky/Louisville", "Eastern (Louisville)"],
  ["America/Chicago", "Central (Chicago)"],
  ["America/Denver", "Mountain (Denver)"],
  ["America/Boise", "Mountain (Boise)"],
  ["America/Phoenix", "Arizona (Phoenix)"],
  ["America/Los_Angeles", "Pacific (Los Angeles)"],
  ["America/Anchorage", "Alaska (Anchorage)"],
  ["Pacific/Honolulu", "Hawaii (Honolulu)"],
  ["America/Puerto_Rico", "Atlantic (Puerto Rico)"],
];

export const stateName = (code: string): string => STATES.find((s) => s[0] === code)?.[1] ?? code;
export const stateZone = (code: string): string | undefined => STATES.find((s) => s[0] === code)?.[2];
export const zoneName = (tz: string): string => ZONES.find((z) => z[0] === tz)?.[1] ?? tz;

/** "Remote · WA" for a remote job, or undefined. */
export function remoteTag(j: Pick<JobView, "remote">, remoteWord: string): string | undefined {
  return j.remote ? `${remoteWord} · ${j.remote.state}` : undefined;
}

/** The setting: undefined while loading, null until picked (behaves as places). */
export function useWorkStyle() {
  const { api, principal } = useAuth();
  return useQuery({
    queryKey: ["work_style", principal],
    enabled: !!api,
    queryFn: async () => ok(await api!.work_style()) ?? null,
  });
}

export function useSetWorkStyle() {
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: async (style: WorkStyleKey) => ok(await api!.set_work_style(style)),
    onSettled: () =>
      Promise.all([
        qc.invalidateQueries({ queryKey: ["work_style", principal] }),
        qc.invalidateQueries({ queryKey: ["setup", principal] }),
        qc.invalidateQueries({ queryKey: ["team_by_state", principal] }),
      ]),
  });
}

/** The team the person can see, by state and place (counts only). */
export function useTeamByState(enabled = true) {
  const { api, principal } = useAuth();
  return useQuery({
    queryKey: ["team_by_state", principal],
    enabled: !!api && enabled,
    queryFn: async () => ok(await api!.team_by_state()),
  });
}

export { WorkStyleKey };
