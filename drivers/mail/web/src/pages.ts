// A list of any length over several inboxes. It is read in slices of time, and
// a slice keeps its borders. So when new mail arrives only the first slice
// changes, however far somebody has scrolled.

import { type Entry, type NodeRecord, type Only, type Query, useAskAll } from '@node-black/client';
import { useCallback, useEffect, useMemo, useState } from 'react';

const SLICE = 60;
/** A closed slice has no end of its own, so this is only a limit against
 * thousands of messages with the same time. */
const MOST = 1000;

export interface Slice {
  from: number | undefined;
  below: number | undefined;
}

/** The slices between the borders, newest first. The last one is open. */
export function slicesOf(borders: readonly number[]): Slice[] {
  return [...borders, undefined].map((from, i) => ({ from, below: i === 0 ? undefined : borders[i - 1] }));
}

/** Where the next border goes: the oldest thing that is certainly complete. An
 * inbox that has more could still have something between its last one and the
 * last one of another. */
export function borderOf(open: readonly { items: readonly NodeRecord[]; more: boolean }[], by: string): number | undefined {
  const ends = open.filter((one) => one.more).map((one) => Number(one.items.at(-1)?.fields[by] ?? 0));
  return ends.length > 0 ? Math.max(...ends) : undefined;
}

export interface Found {
  inbox: Entry;
  record: NodeRecord;
}

export interface Long {
  found: readonly Found[];
  loading: boolean;
  old: boolean;
  error: Error | undefined;
  bringMore: () => void;
}

/** Records of one type from all of these inboxes, sorted by a time. */
export function useLong(inboxes: readonly Entry[], { kind, only, by, up = false }: { kind: string; only: readonly Only[]; by: string; up?: boolean }): Long {
  const key = JSON.stringify([inboxes.map((one) => one.ref), kind, only, by, up]);
  const [{ of, borders }, setBorders] = useState<{ of: string; borders: readonly number[] }>({ of: key, borders: [] });
  const now = of === key ? borders : [];
  useEffect(() => setBorders((was) => (was.of === key ? was : { of: key, borders: [] })), [key]);

  // What is sorted upward is what somebody put off, which is never much.
  const slices = useMemo(() => (up ? [{ from: undefined, below: undefined }] : slicesOf(now)), [now, up]);
  const inputs = useMemo(() => slices.flatMap(({ from, below }, i) => inboxes.map((inbox) => {
    const tests: Only[] = [...only];
    if (from !== undefined) tests.push({ field: by, is: 'at_least', value: from });
    if (below !== undefined) tests.push({ field: by, is: 'below', value: below });
    const query: Query = { kind, only: tests, sort: [{ field: by, down: !up }], limit: i < slices.length - 1 || up ? MOST : SLICE };
    return { ref: inbox.ref, query };
  })), [key, slices]);
  const answers = useAskAll('query', inputs);

  const open = answers.slice(answers.length - inboxes.length);
  const border = up ? undefined : borderOf(open.map(({ data }) => ({ items: data?.items ?? [], more: data?.more ?? false })), by);
  const found = useMemo(() => {
    const out = answers.flatMap(({ data }, i): Found[] => {
      const inbox = inboxes[i % inboxes.length];
      return inbox && data ? data.items.map((record) => ({ inbox, record })) : [];
    });
    const time = (one: Found) => Number(one.record.fields[by] ?? 0);
    // Below the border something may still be missing.
    const sure = border === undefined ? out : out.filter((one) => time(one) >= border);
    return sure.sort((a, b) => (up ? time(a) - time(b) : time(b) - time(a)) || (a.record.id < b.record.id ? -1 : 1));
  }, [answers, border, by, up]);
  const bringMore = useCallback(() => {
    if (border === undefined) return;
    setBorders((was) => {
      const last = was.of === key ? was.borders : [];
      return last.at(-1) === border ? was : { of: key, borders: [...last, border] };
    });
  }, [border, key]);
  return {
    found,
    loading: inboxes.length > 0 && answers.some((one) => one.loading) && found.length === 0,
    old: answers.some((one) => one.old),
    error: answers.find((one) => one.error && !one.data)?.error,
    bringMore,
  };
}
