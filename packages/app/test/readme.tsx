// The examples in README.md, so they have to compile.

import { addAs, App, type KindEmbed, NodeScreen, type DriverWeb, useOfNode, useShape } from '@node-black/app';
import { type Client, type Entry, type NodeRecord, useRecords, type Wire } from '@node-black/client';
import { Browse, Embed, List, Loading, Nothing, say } from '@node-black/ui';

export default function Tasks({ node }: { node: Entry }) {
  const { records, loading } = useRecords(node.ref, { kind: 'task' });
  return (
    <NodeScreen node={node}>
      {loading ? <Loading /> : records.length === 0 ? <Nothing title="No tasks yet" /> : (
        <Browse label="Tasks" things={records} draw={(one) => ({ id: one.id, name: String(one.fields.title) })} onOpen={() => {}} />
      )}
    </NodeScreen>
  );
}

export function TasksEmbed({ node }: KindEmbed) {
  const { records } = useRecords(node.ref, { kind: 'task', limit: 8 });
  return <Embed {...useOfNode(node)}><List label={node.name} rows={records.map((one) => ({ id: one.id, name: String(one.fields.title) }))} /></Embed>;
}

export const One = ({ wire, me, calendar, users }: { wire: Wire; me: string; calendar: DriverWeb; users: DriverWeb }) => <App wire={wire} me={me} drivers={[calendar, users]} only="calendar" />;

export function useDue(list: Entry | undefined, record: NodeRecord, due: number) {
  const { as, loading } = useShape(list, 'tasks');
  return { loading, name: as?.fields.due, holds: as?.holds('due'), now: as?.read(record), change: as?.write({ due }) };
}

export async function makeTask(client: Client, list: Entry, { title, due, me, letter, subject }: { title: string; due: number; me: string; letter: string; subject: string }) {
  const added = await addAs(client, list, 'tasks', { title, due, who: [me] }, { from: { ref: letter, name: subject, says: 'From the mail' } });
  if (added) say(`${title} is in ${list.name}`, added.undo);
}
