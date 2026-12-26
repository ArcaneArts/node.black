// What is going on with the things in a folder.

import { type Entry, useAskAll, useGoing } from '@node-black/client';
import type { Live } from '@node-black/ui';
import { useMemo } from 'react';
import { useKinds, useMe } from '../setup.tsx';

/** Something on another server that has not arrived there, though it was changed a
 * while ago. Most of it takes a second, and nobody needs to hear of that. */
export function goingAway({ away, changed }: Pick<Entry, 'away' | 'changed'>): Live | undefined {
  if (!away?.waiting) return undefined;
  // Why, says its page, and the strip above the folder.
  if (away.trouble) return { tone: 'trouble', text: 'Only here so far' };
  return Date.now() - (changed ?? 0) > 10_000 ? { tone: 'moving', text: 'On its way to the other server' } : undefined;
}

/** What a server says begins in the middle of a sentence. */
export const sentence = (text: string): string => `${text.slice(0, 1).toUpperCase()}${text.slice(1)}${/[.?!]$/.test(text) ? '' : '.'}`;

/** What each row says is going on: what its driver reports, or who is there. */
export function useNow(nodes: readonly Entry[]): ReadonlyMap<string, Live> {
  const { nowOf } = useKinds();
  const { online } = useGoing();
  const me = useMe();
  // A folder with thousands of files would be thousands of questions.
  const few = nodes.length <= 300 ? nodes : [];
  // What is still being sent, and what a driver lists, is not a node yet.
  const asks = few.filter((one) => one.level !== null && one.rev !== null && (one.kind !== 'folder' || one.away?.waiting === true));
  const statuses = useAskAll('get_status', asks.map((one) => ({ ref: one.ref })));
  const seen = useAskAll('here', online ? asks.filter((one) => one.kind === 'file' || one.kind === 'user').map((one) => ({ ref: one.ref })) : []);
  return useMemo(() => {
    const out = new Map<string, Live>();
    asks.forEach((one, i) => {
      const live = nowOf(one, statuses[i]?.data) ?? goingAway(one);
      if (live) out.set(one.ref, live);
      else if (one.ref === `node:${me?.user.id}`) out.set(one.ref, { tone: 'quiet', text: 'You' });
    });
    asks.filter((one) => one.kind === 'file' || one.kind === 'user').forEach((one, i) => {
      // Once each, however many windows they have open.
      const [first, ...rest] = (seen[i]?.data ?? []).filter((who, at, all) => who.user.id !== me?.user.id && all.findIndex((other) => other.user.id === who.user.id) === at);
      if (!first || out.has(one.ref)) return;
      const typing = (first.place as { typing?: unknown } | null)?.typing === true;
      out.set(one.ref, { tone: 'quiet', text: `${first.user.name}${rest.length > 0 ? ` and ${rest.length} more are` : ' is'} ${typing ? 'editing' : 'here'}` });
    });
    return out;
  }, [statuses, seen, nowOf, me]);
}

/** The most urgent thing going on right inside a folder, with the name of what
 * has it. A child that is fine or only busy says nothing about its folder. */
export function useTrouble(nodes: readonly Entry[]): Live | undefined {
  const now = useNow(nodes);
  return useMemo(() => {
    const said = nodes.flatMap((one) => { const live = now.get(one.ref); return live ? [{ name: one.name, live }] : []; });
    const worst = said.find(({ live }) => live.tone === 'trouble') ?? said.find(({ live }) => live.tone === 'attention');
    return worst && { ...worst.live, text: `${worst.name}: ${worst.live.text}` };
  }, [nodes, now]);
}
