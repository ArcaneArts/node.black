// The next days of a calendar, to look at. Pressing an event opens it in the app.

import { type KindQuick, useAddress } from '@node-black/app';
import { useAsk } from '@node-black/client';
import { List, Loading, Nothing, QuickPage, type Row, Section, Text, useClock, useWords } from '@node-black/ui';
import { CalendarDays } from 'lucide-react';
import { useMemo } from 'react';
import { DAY, toDate, zoneClock } from './days.ts';
import type { Seen } from './events.ts';

/** How far ahead, and how many of them. */
const [DAYS, MOST] = [60, 40];

export default function CalendarQuick({ node }: KindQuick) {
  const address = useAddress();
  const { heading, clock, fromDate } = useWords();
  const { now, timeZone: zone } = useClock();
  const today = Math.floor(zoneClock(zone).toClock(now()) / DAY);
  const input = useMemo(() => ({ ref: node.ref, action: 'look', input: { from: toDate(today), to: toDate(today + DAYS), zone, limit: MOST } }), [node.ref, today, zone]);
  const { data, error } = useAsk('call', input);
  const events = (data?.reply as { events?: Seen[] } | undefined)?.events;
  if (error) return <QuickPage><Nothing title="It cannot be shown right now">{error.message}</Nothing></QuickPage>;
  if (!events) return <QuickPage><Loading /></QuickPage>;
  if (events.length === 0) return <QuickPage><Nothing icon={CalendarDays} title="Nothing in the next two months">What comes later is in the calendar.</Nothing></QuickPage>;
  const days = new Map<string, Row[]>();
  for (const one of events) {
    const whole = typeof one.start === 'string';
    // What began before is still going on.
    const day = heading(Math.max(now(), typeof one.start === 'number' ? one.start : fromDate(one.start) ?? 0));
    const time = whole ? 'All day' : `${clock(Number(one.start))} to ${clock(Number(one.end))}`;
    days.set(day, [...(days.get(day) ?? []), {
      id: one.key ?? `${one.id} ${one.start}`, name: one.title, tint: one.color ?? 'blue', gone: one.status === 'cancelled',
      note: [time, one.place, one.status === 'maybe' && 'Not sure yet'].filter(Boolean).join(', '), to: address(node, { at: { kind: 'record', type: 'event', id: one.id } }),
    }]);
  }
  return (
    <QuickPage room="reading">
      {[...days].map(([day, rows]) => <Section key={day} title={day} quiet><List label={day} rows={rows} few={MOST} /></Section>)}
      {events.length === MOST && <Section><Text quiet small>And more. Open it to see the rest.</Text></Section>}
    </QuickPage>
  );
}
