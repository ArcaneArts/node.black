import { type Entry, useRecords } from '@node-black/client';
import { Look, useWords } from '@node-black/ui';

/** The next few events, for the panel beside a list. */
export default function CalendarLook({ node }: { node: Entry }) {
  const { heading, clock } = useWords();
  const { records } = useRecords(node.ref, { kind: 'event', sort: [{ field: 'start' }], limit: 4 });
  if (records.length === 0) return <Look of={{ as: 'nothing' }} />;
  return <Look of={{ as: 'inside', inside: records.map((one) => ({ name: String(one.fields.title), note: `${heading(Number(one.fields.start))}, ${clock(Number(one.fields.start))}` })) }} />;
}
