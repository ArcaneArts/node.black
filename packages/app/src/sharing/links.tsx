// Links that show something to anybody who has them, without an account. Whoever
// decides who can open it makes them, sees all of them, and ends them.

import { type Access, type Entry, type OpenLink, targetOf, useClient, useGoing } from '@node-black/client';
import { Act, ActRow, Code, copyText, Form, List, quoted, type Row, say, Section, Text, useWords } from '@node-black/ui';
import { Copy, Link } from 'lucide-react';
import { useState } from 'react';
import { toOpen } from '../open/address.ts';
import { useLinks, useSetup } from '../setup.tsx';
import { called } from './words.ts';

export function LinkList({ node, access, me, onMake }: { node: Entry; access: Access; me: string; onMake: (() => void) | undefined }) {
  const client = useClient();
  const { ago } = useWords();
  const end = (one: OpenLink) => {
    if (one.to) client.do('end_link', { ref: one.to.ref, id: one.id }, { onDone: () => say('That link does not work any more', one.by.id === me ? () => { client.do('set_connection', { id: one.id, on: true }); } : undefined) });
  };
  const byId = new Map(access.links.map((one) => [one.id, one]));
  const rows = access.links.map((one): Row => ({
    id: one.id, name: one.name, icon: Link,
    note: [
      one.to?.ref !== node.ref && `Shows all of ${one.to?.name ?? 'a folder above'}`,
      `${one.by.id === me ? 'You' : one.by.name} made it ${ago(one.made)}`,
      one.until !== null && `ends ${ago(one.until)}`,
      one.used !== null && `last used ${ago(one.used)}`,
    ].filter(Boolean).join(' · '),
  }));
  if (!onMake && rows.length === 0) return null;
  return (
    <Section title="Anybody with a link" quiet {...(onMake && { act: <Act plain do={{ label: 'Make a link', does: onMake }} /> })}>
      {rows.length > 0 && <List label="Links for anybody" rows={rows} acts={[{ id: 'link.end', label: 'End it', not: (row: Row) => (byId.get(row.id)?.to ? undefined : 'Whoever decides about that folder can'), does: (row: Row) => { const one = byId.get(row.id); if (one) end(one); } }]} />}
    </Section>
  );
}

/** A new one. Nobody can look until the button is pressed, and the link itself is
 * shown once: the server keeps only enough to recognize it. */
export function MakeLink({ node, onClose }: { node: Entry; onClose: () => void }) {
  const client = useClient();
  const { online } = useGoing();
  const links = useLinks();
  const { drivers } = useSetup();
  const says = drivers.flatMap((one) => Object.entries(one.kinds)).find(([kind]) => kind === node.kind)?.[1].opened?.says;
  const [made, setMade] = useState<string | null>(null);
  const copy = (address: string) => void copyText(address).then((worked) => { if (worked) say('Link copied'); });
  if (made) {
    return (
      <>
        <Text>Whoever has this link can open {called(node)}. Copy it now, it is not shown again.</Text>
        <Text><Code>{made}</Code></Text>
        <ActRow><Act do={{ label: 'Done', does: onClose }} /><Act main do={{ label: 'Copy', icon: Copy, does: () => copy(made) }} /></ActRow>
      </>
    );
  }
  return (
    <>
      <Text>{says ?? 'Anybody who has the link can look and download, without signing in.'}{node.holds_nodes && ' What has its own list of people stays closed.'}</Text>
      <Form
        does="Make the link" onCancel={onClose}
        fields={[
          { id: 'name', name: 'What it is for', holds: 'text', help: 'Only you and other Admins read this' },
          { id: 'until', name: 'Ends', holds: 'time', example: 'Never' },
        ]}
        onSave={async ({ name, until }) => {
          if (!online) return { name: 'There is no connection' };
          const { key } = await client.do('make_link', { ref: node.ref, ...(typeof name === 'string' && name.trim() && { name }), ...(typeof until === 'number' && { until }) }).done;
          setMade(links.to(toOpen(key)));
          return undefined;
        }}
      />
      <Text quiet small><Code>{`nbk link ${quoted(targetOf(node))}`}</Code></Text>
    </>
  );
}
