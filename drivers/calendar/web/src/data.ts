// What there is to draw: every calendar somebody can open, month by month, and
// anything else with a date.

import type { Entry, Input } from '@node-black/client';
import { refToRecord, useAskAll, useClient, useList } from '@node-black/client';
import { useKinds } from '@node-black/app';
import { type Tint, TINTS } from '@node-black/ui';
import { useMemo } from 'react';
import { addMonths, DAY, type DayNumber, monthOf, toDate, type ZoneClock } from './days.ts';
import { colored, named, place, type Placed, row, type Seen } from './events.ts';

/** A calendar on the list, with how whoever looks wants to see it. */
export interface Listed {
  node: Entry;
  tint: Tint;
  hidden: boolean;
  /** Whether new events can go in it. */
  writes: boolean;
  /** Has things with a date, and is no calendar of ours. */
  other: boolean;
}

interface LookReply {
  events: Seen[];
  more: boolean;
  color?: Tint;
  hidden?: boolean;
  follows?: boolean;
}

export const lookInput = (ref: string, month: DayNumber, zone: string): Input<'call'> => ({
  ref, action: 'look', input: { from: toDate(month), to: toDate(addMonths(month, 1)), zone },
});

/** Every calendar, and everything in it between two days. Months that were seen
 * once are there at once the next time, also without a connection. */
export function useEvents(from: DayNumber, to: DayNumber, zone: ZoneClock): { events: readonly Placed[]; calendars: readonly Listed[]; loading: boolean; old: boolean; error: Error | undefined } {
  const { kind } = useKinds();
  const { me } = useClient();
  const { items, loading: finding, old, error } = useList('find', { shape: 'events' });
  const nodes = useMemo(() => named(items, me), [items, me]);
  const months = useMemo(() => {
    const all: DayNumber[] = [];
    for (let month = monthOf(from); month <= to; month = addMonths(month, 1)) all.push(month);
    return all;
  }, [from, to]);
  const ours = useMemo(() => nodes.filter((one) => one.kind === 'calendar'), [nodes]);
  const others = useMemo(() => nodes.filter((one) => one.kind !== 'calendar'), [nodes]);

  const asked = useMemo(() => ours.flatMap((node) => months.map((month) => lookInput(node.ref, month, zone.name))), [ours, months, zone]);
  const answers = useAskAll('call', asked);
  const queries = useMemo(() => others.flatMap((node) => {
    const gives = kind(node.kind)?.provides.filter((one) => one.shape === 'events' || one.shape === 'tasks') ?? [];
    return gives.map((one) => {
      const field = one.fields.start ?? one.fields.due ?? '';
      const holds = kind(node.kind)?.records.find((r) => r.id === one.record)?.fields.find((f) => f.id === field)?.holds;
      const edge = (day: DayNumber) => (holds === 'date' ? toDate(day) : zone.toMoment(day * DAY));
      const only = [{ field, is: 'at_least' as const, value: edge(from) }, { field, is: 'below' as const, value: edge(to + 1) }];
      return { node, one, input: { ref: node.ref, query: { kind: one.record, only, limit: 500 } } };
    });
  }), [others, kind, from, to, zone]);
  const rows = useAskAll('query', useMemo(() => queries.map((one) => one.input), [queries]));

  const calendars = useMemo(() => {
    const colors = colored(nodes, TINTS);
    return nodes.map((node): Listed => {
      const at = ours.findIndex((one) => one.ref === node.ref);
      const reply = at === -1 ? undefined : answers[at * months.length]?.data?.reply as LookReply | undefined;
      return {
        node, tint: reply?.color ?? colors.get(node.ref) ?? 'blue', hidden: reply?.hidden ?? false,
        writes: at !== -1 && node.level !== 'read' && !reply?.follows, other: at === -1,
      };
    });
  }, [nodes, ours, answers, months.length]);

  const events = useMemo(() => {
    const all = new Map<string, Placed>();
    const listed = new Map<string, Listed>(calendars.map((one) => [one.node.ref, one]));
    asked.forEach(({ ref }, i) => {
      const calendar = listed.get(ref);
      const reply = answers[i]?.data?.reply as LookReply | undefined;
      if (!calendar || calendar.hidden || !reply) return;
      for (const seen of reply.events) {
        const one = place(seen, calendar.node, calendar.tint, zone, calendar.writes);
        all.set(one.uid, one);
      }
    });
    queries.forEach(({ node, one }, i) => {
      const calendar = listed.get(node.ref);
      if (!calendar || calendar.hidden) return;
      for (const record of rows[i]?.data?.items ?? []) {
        const made = row(record, refToRecord(node.ref, record.kind, record.id), one.fields, node, calendar.tint, zone);
        if (made) all.set(made.uid, made);
      }
    });
    return [...all.values()];
  }, [asked, answers, queries, rows, calendars, zone]);

  return { events, calendars, loading: finding || answers.some((one) => one.loading), old: old || answers.some((one) => one.old), error };
}
