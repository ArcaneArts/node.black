// What there is to draw: every calendar somebody can open, month by month, and
// anything else with a date.

import type { Entry, Input } from '@node-black/client';
import { refToRecord, useAskAll, useClient, useList } from '@node-black/client';
import { shapeOf } from '@node-black/app';
import { type Shade, type Tint, TINTS } from '@node-black/ui';
import { useEffect, useMemo } from 'react';
import { useAway } from './away.ts';
import { sayColors } from './beside.ts';
import { addMonths, DAY, type DayNumber, monthOf, toDate, type ZoneClock } from './days.ts';
import { colored, named, place, type Placed, row, type Seen } from './events.ts';

/** A calendar on the list, with how whoever looks wants to see it. */
export interface Listed {
  node: Entry;
  tint: Tint | Shade;
  hidden: boolean;
  /** Whether new events can go in it. */
  writes: boolean;
  /** Has things with a date, and is no calendar of ours. */
  other: boolean;
}

interface LookReply {
  events: Seen[];
  more: boolean;
  hidden?: boolean;
  follows?: boolean;
}

export const lookInput = (ref: string, month: DayNumber, zone: string): Input<'call'> => ({
  ref, action: 'look', input: { from: toDate(month), to: toDate(addMonths(month, 1)), zone },
});

/** Every calendar, and everything in it between two days. Months that were seen
 * once are there at once the next time, also without a connection. With `only`, what
 * is in that one alone, also if it is hidden among the others. */
export function useEvents(from: DayNumber, to: DayNumber, zone: ZoneClock, only?: string): { events: readonly Placed[]; calendars: readonly Listed[]; loading: boolean; old: boolean; error: Error | undefined } {
  const { me } = useClient();
  const { items, loading: finding, old, error } = useList('find', { shape: 'events' });
  // Most lists of tasks are both, and some are only this.
  const { items: tasks } = useList('find', { shape: 'tasks' });
  const nodes = useMemo(() => named([...items, ...tasks.filter((one) => !items.some((each) => each.ref === one.ref))], me), [items, tasks, me]);
  const months = useMemo(() => {
    const all: DayNumber[] = [];
    for (let month = monthOf(from); month <= to; month = addMonths(month, 1)) all.push(month);
    return all;
  }, [from, to]);
  const ours = useMemo(() => nodes.filter((one) => one.kind === 'calendar'), [nodes]);
  const others = useMemo(() => nodes.filter((one) => one.kind !== 'calendar'), [nodes]);

  const asked = useMemo(() => ours.flatMap((node) => months.map((month) => lookInput(node.ref, month, zone.name))), [ours, months, zone]);
  const answers = useAskAll('call', asked);
  // People make the columns of a table, so each one is asked which of them is the
  // date.
  const said = useAskAll('describe', useMemo(() => others.map(({ ref }) => ({ ref })), [others]));
  const queries = useMemo(() => others.flatMap((node, i) => {
    const shapes = ['events', 'tasks'].flatMap((name) => shapeOf(said[i]?.data?.kind, name) ?? []);
    const [first, second] = shapes;
    // A row that is both is there once, and knows whether it is done.
    const gives = first && second?.record === first.record ? [{ ...first, fields: { ...first.fields, ...second.fields } }] : shapes;
    return gives.flatMap((one) => {
      const [field, holds] = one.fields.start ? [one.fields.start, first?.holds('start')] : [one.fields.due, one.holds('due')];
      // A list of tasks does not have to have dates.
      if (!field) return [];
      const edge = (day: DayNumber) => (holds === 'date' ? toDate(day) : zone.toMoment(day * DAY));
      const only = [{ field, is: 'at_least' as const, value: edge(from) }, { field, is: 'below' as const, value: edge(to + 1) }];
      return { node, one, input: { ref: node.ref, query: { kind: one.record, only, limit: 500 } } };
    });
  }), [others, said, from, to, zone]);
  const rows = useAskAll('query', useMemo(() => queries.map((one) => one.input), [queries]));

  const away = useAway();
  const calendars = useMemo(() => {
    const colors = colored(nodes, TINTS);
    return nodes.map((node): Listed => {
      const at = ours.findIndex((one) => one.ref === node.ref);
      const reply = at === -1 ? undefined : answers[at * months.length]?.data?.reply as LookReply | undefined;
      return {
        node, tint: node.look?.color ?? colors.get(node.ref) ?? 'blue', hidden: at === -1 ? away.has(node.ref) : reply?.hidden ?? false,
        writes: at !== -1 && node.level !== 'read' && !reply?.follows, other: at === -1,
      };
    });
  }, [nodes, ours, answers, months.length, away]);

  useEffect(() => sayColors(calendars), [calendars]);

  const events = useMemo(() => {
    const all = new Map<string, Placed>();
    // One that is gone, or closed to them by now, leaves all the others.
    const alone = calendars.find((one) => one.node.ref === only);
    const listed = new Map<string, Listed>((alone ? [alone] : calendars.filter((one) => !one.hidden)).map((one) => [one.node.ref, one]));
    asked.forEach(({ ref }, i) => {
      const calendar = listed.get(ref);
      const reply = answers[i]?.data?.reply as LookReply | undefined;
      if (!calendar || !reply) return;
      for (const seen of reply.events) {
        const one = place(seen, calendar.node, calendar.tint, zone, calendar.writes);
        all.set(one.uid, one);
      }
    });
    queries.forEach(({ node, one }, i) => {
      const calendar = listed.get(node.ref);
      if (!calendar) return;
      for (const record of rows[i]?.data?.items ?? []) {
        const made = row(record, refToRecord(node.ref, record.kind, record.id), one.fields, node, calendar.tint, zone);
        if (made) all.set(made.uid, made);
      }
    });
    return [...all.values()];
  }, [asked, answers, queries, rows, calendars, zone, only]);

  return { events, calendars, loading: finding || answers.some((one) => one.loading), old: old || answers.some((one) => one.old), error };
}
