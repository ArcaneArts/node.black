// Every event from every calendar in one list. The app finds the calendars and
// owns nothing: share one in the tree and it appears here.

import { type AppScreen, callAction, go, toRef, useKinds, useOfflineStrip } from '@node-black/app';
import { type Entry, type NodeRecord, useAskAll, useClient, useDo, useList } from '@node-black/client';
import { Act, acts, Browse, Loading, Nothing, say, Screen, type Thing, TINTS, useWords } from '@node-black/ui';
import { CalendarDays, FolderSearch, Plus, Trash2 } from 'lucide-react';
import { useCallback, useMemo } from 'react';

interface Event {
  calendar: Entry;
  record: NodeRecord;
  start: number;
}

export default function ExampleCalendar({ open }: AppScreen) {
  const client = useClient();
  const act = useDo();
  const { kind } = useKinds();
  const { heading, clock } = useWords();
  const strip = useOfflineStrip();
  const { items: calendars, loading } = useList('find', { shape: 'events' });
  const answers = useAskAll('query', calendars.map((one) => ({ ref: one.ref, query: { kind: 'event', sort: [{ field: 'start' }], limit: 200 } })));
  const events = useMemo(() => calendars.flatMap((calendar, i) => (answers[i]?.data?.items ?? []).map((record): Event => ({ calendar, record, start: Number(record.fields.start) }))).sort((a, b) => a.start - b.start), [calendars, answers]);
  const draw = useCallback((one: Event): Thing => ({
    id: `${one.calendar.ref}#${one.record.id}`, name: String(one.record.fields.title), note: `${clock(one.start)}, ${one.calendar.name}`, tint: TINTS[calendars.indexOf(one.calendar) % TINTS.length],
  }), [calendars, clock]);

  const event = useMemo(() => acts<Event>()('event', {
    show: { label: 'Show in tree', icon: FolderSearch, does: ({ calendar }) => go(toRef(calendar.ref)) },
    remove: {
      label: 'Remove', icon: Trash2, keys: 'Backspace', not: ({ calendar }) => (calendar.level === 'read' ? 'Needs Write' : undefined),
      does: ({ calendar, record }) => {
        const it = act('call', { ref: calendar.ref, action: 'remove', on: record.id }, {
          waits: true,
          // Shows it gone before the server has answered.
          guess: (op, input, answer) => (op === 'query' && 'ref' in input && input.ref === calendar.ref && 'items' in answer ? { ...answer, items: (answer.items as NodeRecord[]).filter((one) => one.id !== record.id) } : answer),
        });
        say(`${String(record.fields.title)} is removed`, it.undo);
      },
    },
  }), [act]);

  // New ones go in the calendar somebody came from, or the first they can change.
  const into = calendars.find((one) => one.ref === open) ?? calendars.find((one) => one.level !== 'read');
  const manifest = into && kind(into.kind);
  const adds = manifest?.actions.find((one) => one.id === 'add');
  return (
    <Screen title="Example calendar" strip={strip} main={into && manifest && adds && <Act main do={{ label: 'New event', icon: Plus, keys: 'C', does: () => callAction({ client, kind: manifest, action: adds, node: into }) }} />}>
      {loading ? <Loading /> : events.length === 0 ? <Nothing title="No events yet" icon={CalendarDays}>Events from every calendar you can open show up here.</Nothing> : (
        <Browse label="Events" lines={2} things={events} draw={draw} group={(one) => heading(one.start)} acts={[event.show, '-', event.remove]} onOpen={(one) => go(toRef(one.calendar.ref))} />
      )}
    </Screen>
  );
}
