// What is in a calendar file, on the page of that file. The file stays what it
// is. Its events can be taken into a calendar, or a new one is made from it.

import { type FileBody, go, toApp } from '@node-black/app';
import { type Entry, useClient, useList } from '@node-black/client';
import { Act, ActRow, Dialog, List, Loading, Nothing, type Row, say, Section, show, Text, useClock } from '@node-black/ui';
import { CalendarDays, CalendarPlus, CalendarX } from 'lucide-react';
import { useMemo, useState } from 'react';
import { zoneClock } from './days.ts';
import { whenOf } from './event-panel.tsx';
import { named } from './events.ts';
import { eventsIn } from './read-file.ts';

/** More than this is not read as a list by anybody. */
const MOST = 200;
const many = (count: number) => (count === 1 ? '1 event' : `${count} events`);

export default function CalendarFile({ node, text }: FileBody) {
  const client = useClient();
  const { timeZone, hour12 } = useClock();
  const events = useMemo(() => eventsIn(text, zoneClock(timeZone)), [text, timeZone]);
  const [busy, setBusy] = useState(false);
  if (!events) return <Nothing title="This is not a calendar" icon={CalendarX}>Its name says so, but there are no events in it.</Nothing>;
  if (events.length === 0) return <Nothing title="No events in this file" icon={CalendarDays} />;

  /** The driver reads the file itself, so nothing has to be sent. */
  const take = async (calendar: { ref: string; name: string }) => {
    const it = client.do('call', { ref: calendar.ref, action: 'receive', input: { file: node.ref } }, { quiet: true });
    const { count = 0, left_out: out = [] } = (await it.done).reply as { count?: number; left_out?: readonly unknown[] };
    say(`${many(count)} added to ${calendar.name}${out.length > 0 ? `, ${out.length} left out` : ''}`, it.undo);
    go(`${toApp('calendar')}?open=${encodeURIComponent(calendar.ref)}`);
  };
  const make = async () => {
    setBusy(true);
    try {
      // Beside the file, or in their own folder if they may not add things there.
      const folder = node.level === 'read' ? undefined : node.above.at(-1);
      const name = node.name.replace(/\.[^.]+$/, '') || 'calendar';
      const { entry } = await client.do('create', { in: folder?.ref ?? client.me, name, kind: 'calendar', rename: true }, { quiet: true }).done;
      await take(entry);
    } catch (e) {
      say(e instanceof Error ? e.message : String(e));
      setBusy(false);
    }
  };
  const rows = events.slice(0, MOST).map((one, i): Row => ({
    id: String(i), name: one.title, gone: one.off, note: [whenOf(one, hour12), one.repeats && 'repeats', one.place].filter(Boolean).join(', '),
  }));
  const not = () => (busy ? 'It is being made' : undefined);
  return (
    <>
      <ActRow>
        <Act main do={{ label: 'Add to a calendar', icon: CalendarPlus, does: () => show((close) => <Into count={events.length} take={take} onClose={close} />) }} />
        <Act do={{ label: 'Make a calendar from it', icon: CalendarDays, not, does: () => void make() }} />
      </ActRow>
      <Section title={many(events.length)} quiet>
        <List label="Events" rows={rows} few={20} />
        {events.length > MOST && <Text quiet>And {events.length - MOST} more.</Text>}
      </Section>
    </>
  );
}

function Into({ count, take, onClose }: { count: number; take: (calendar: Entry) => Promise<void>; onClose: () => void }) {
  const { items, loading } = useList('find', { kind: 'calendar' });
  const { me } = useClient();
  const mine = named(items, me).filter((one) => one.level === 'write' || one.level === 'admin');
  const [busy, setBusy] = useState<string | null>(null);
  const pick = async (row: Row) => {
    const calendar = mine.find((one) => one.ref === row.id);
    if (!calendar || busy) return;
    setBusy(calendar.ref);
    try {
      await take(calendar);
      onClose();
    } catch (e) {
      say(e instanceof Error ? e.message : String(e));
      setBusy(null);
    }
  };
  return (
    <Dialog title={`Add ${many(count)} to`} onClose={onClose}>
      {loading ? <Loading /> : mine.length === 0 ? <Nothing title="No calendar you can change" icon={CalendarDays}>Make one from this file.</Nothing>
        : <List label="Calendars" rows={mine.map((one) => ({ id: one.ref, name: one.name, icon: CalendarDays, dim: busy !== null && busy !== one.ref }))} onOpen={(row) => void pick(row)} />}
    </Dialog>
  );
}
