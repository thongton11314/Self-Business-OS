// Optimistic saves (#44): the screen shows a change as soon as it is made, the
// update call (1 to 2 s on ICP) runs behind it, and a failure puts the cached
// data back and leaves a message. Use it for small edits whose result is easy
// to predict, such as ticking a task done; money postings still wait for the
// canister's answer.
import { useMutation, useQueryClient, type QueryKey } from "@tanstack/react-query";

type Snapshot = [QueryKey, unknown][];

export function useOptimisticSave<V, R, D>(opts: {
  /** Every cached query under this key prefix gets the change. */
  queryKey: QueryKey;
  /** The update call. */
  save: (vars: V) => Promise<R>;
  /** The cached data as it will be once the save succeeds. */
  apply: (data: D, vars: V) => D;
}) {
  const qc = useQueryClient();
  return useMutation<R, Error, V, { before: Snapshot }>({
    mutationFn: opts.save,
    onMutate: async (vars) => {
      await qc.cancelQueries({ queryKey: opts.queryKey });
      const before = qc.getQueriesData({ queryKey: opts.queryKey });
      qc.setQueriesData<D>({ queryKey: opts.queryKey }, (data) => (data === undefined ? data : opts.apply(data, vars)));
      return { before };
    },
    onError: (_e, _vars, ctx) => {
      for (const [key, data] of ctx?.before ?? []) qc.setQueryData(key, data);
    },
    onSettled: () => qc.invalidateQueries({ queryKey: opts.queryKey }),
  });
}
