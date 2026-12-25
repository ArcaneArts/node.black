import { type Entry, useAsk } from '@node-black/client';
import { Look, useClock, useWords } from '@node-black/ui';
import { useMemo } from 'react';
import { DAY, toDate, zoneClock } from './days.ts';
import type { Seen } from './events.ts';

/** The next few events, for the panel beside a list. */
export default function CalendarLook({ node }: { node: Entry }) {
  const { heading, clock, fromDate } = useWords();
  const { now, timeZone: zone } = useClock();
  const today = Math.floor(zoneClock(zone).toClock(now()) / DAY);
  const input = useMemo(() => ({ ref: node.ref, action: 'look', input: { from: toDate(today), to: toDate(today + 60), zone, limit: 5 } }), [node.ref, today, zone]);
  const { data } = useAsk('call', input);
  const events = (data?.reply as { events?: Seen[] } | undefined)?.events ?? [];
  if (events.length === 0) return <Look of={{ as: 'nothing' }} />;
  const when = ({ start }: Seen) => (typeof start === 'number' ? `${heading(start)}, ${clock(start)}` : heading(fromDate(start) ?? 0));
  return <Look of={{ as: 'inside', inside: events.map((one) => ({ name: one.title, note: when(one) })) }} />;
}
