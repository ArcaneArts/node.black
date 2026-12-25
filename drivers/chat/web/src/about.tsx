// What a channel is about, who is in it, and what somebody hears of it.

import { callAction, KeepHere, useKinds, WhoHas } from '@node-black/app';
import { type Entry, refToRecord, useAsk, useClient } from '@node-black/client';
import { Act, Heading, OneOf, Section, Text } from '@node-black/ui';
import { Pencil } from 'lucide-react';

const HEARS = [{ id: 'all', name: 'All' }, { id: 'mentions', name: 'Mentions' }, { id: 'nothing', name: 'Nothing' }] as const;
type Hears = (typeof HEARS)[number]['id'];

export function About({ node }: { node: Entry }) {
  const client = useClient();
  const { kind, leadOf } = useKinds();
  const { data: about } = useAsk('get_record', { ref: refToRecord(node.ref, 'about', 'about') });
  const { data: hear } = useAsk('get_record', { ref: refToRecord(node.ref, 'hear', 'hear') });
  const text = (field: string) => String(about?.record.fields[field] ?? '');
  const direct = node.kind === 'direct';
  const manifest = kind(node.kind);
  const edits = manifest?.actions.find((one) => one.id === 'topic');
  const start = { topic: text('topic'), description: text('description') };
  return (
    <>
      <Heading lead={leadOf(node)} name={node.name}>{text('topic') || undefined}</Heading>
      {text('description') && <Text>{text('description')}</Text>}
      {manifest && edits && node.level !== 'read' && !direct && <Act plain do={{ label: start.topic ? 'Change the topic' : 'Add a topic', icon: Pencil, does: () => callAction({ client, kind: manifest, action: edits, node, start }) }} />}
      <Section title="Tell me about" quiet>
        <OneOf<Hears>
          label="What you hear of this" options={HEARS} value={(hear?.record.fields.notices as Hears | undefined) ?? (direct ? 'all' : 'mentions')}
          onPick={(notices) => { client.do('call', { ref: node.ref, action: 'hear', on: null, input: { notices } }, { waits: true }); }}
        />
      </Section>
      <WhoHas node={node} />
      <KeepHere node={node} />
    </>
  );
}
