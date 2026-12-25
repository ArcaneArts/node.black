// The examples in README.md, so they have to compile.

import { App, NodeScreen, type DriverWeb } from '@node-black/app';
import { type Entry, useRecords, type Wire } from '@node-black/client';
import { Browse, Loading, Nothing } from '@node-black/ui';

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

export const One = ({ wire, me, calendar, users }: { wire: Wire; me: string; calendar: DriverWeb; users: DriverWeb }) => <App wire={wire} me={me} drivers={[calendar, users]} only="calendar" />;
