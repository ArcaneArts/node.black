// What an automation says, with the names of everything in it, for its page and for a
// look at it.

import { type Description, type Entry, type NodeRecord, useAsk, useAskAll, useList, useRecords } from '@node-black/client';
import { useMemo } from 'react';
import { type Plan, readPlan } from './model.ts';
import type { Names } from './say.ts';
import { type KindsAt, startRecord } from './values.ts';

const START = { kind: 'start', limit: 1 };
const STEPS = { kind: 'step', limit: 200 };
const TITLES = { kind: 'title', limit: 200 };
const RUNS = { kind: 'run', sort: [{ field: 'at', down: true }], limit: 50 };
const NONE: readonly NodeRecord[] = [];

/** What is at every place it uses. A place that this person cannot open has
 * nothing. */
function usePlaces(refs: readonly string[]): ReadonlyMap<string, Description> {
  const inputs = useMemo(() => refs.map((ref) => ({ ref })), [refs]);
  const all = useAskAll('describe', inputs);
  return useMemo(() => new Map(refs.flatMap((ref, i) => { const data = all[i]?.data; return data ? [[ref, data] as const] : []; })), [refs, all]);
}

export function usePlan(node: Entry) {
  const { items: users } = useList('avatars', {});
  const start = useAsk('query', { ref: node.ref, query: START });
  const steps = useAsk('query', { ref: node.ref, query: STEPS });
  const titles = useRecords(node.ref, TITLES);
  const { records: runs } = useRecords(node.ref, RUNS);
  const first = start.data?.items ?? NONE;
  const others = steps.data?.items ?? NONE;
  const records = useMemo(() => [...first, ...others, ...titles.records], [first, others, titles.records]);
  const plan = useMemo((): Plan | null => readPlan(records), [records]);
  const refs = useMemo(() => (first[0]?.fields.places ?? []) as string[], [first]);
  const places = usePlaces(refs);
  const kinds: KindsAt = useMemo(() => Object.fromEntries([...places].map(([ref, one]) => [ref, one.kind ?? undefined])), [places]);
  const names: Names = useMemo(() => ({
    place: (ref) => places.get(ref)?.entry.name,
    action: (ref, action) => kinds[ref]?.actions.find((one) => one.id === action)?.name,
    person: (id) => users.find((one) => one.id === id)?.name,
    value: (ref, action, id) => kinds[ref]?.actions.find((one) => one.id === action)?.input.find((one) => one.id === id)?.name,
    field: (id) => (plan ? startRecord(plan.start, kinds)?.fields.find((one) => one.id === id)?.name : undefined),
  }), [places, kinds, users, plan]);
  return { users, plan, places, kinds, names, runs, loading: start.loading || steps.loading, rev: Math.min(start.data?.rev ?? 0, steps.data?.rev ?? 0) };
}
