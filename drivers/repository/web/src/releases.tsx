// Releases, what is protected, and the copy at another host: what an owner looks
// after, below the branches.

import { callAction, download, useKinds } from '@node-black/app';
import { type Entry, type NodeRecord, refToRecord, useClient, useRecords } from '@node-black/client';
import { Act, ActRow, type Acts, Ago, List, Prose, type Row, Section, Status, Tag, Text } from '@node-black/ui';
import { Download, Package, Pencil, Plus, RefreshCw, Shield, Trash2 } from 'lucide-react';
import { useMemo } from 'react';
import { type Rule, ruleOf, saysRule } from './data.ts';
import { usePeople } from './pulls.tsx';

interface Line extends Row { record: NodeRecord }
const words = (value: unknown): string => (typeof value === 'string' ? value : '');

/** Uses an action of the driver, with its form and what is in it already. */
export function useAct(node: Entry): (action: string, on?: NodeRecord, start?: Readonly<Record<string, never>> | Record<string, unknown>) => void {
  const client = useClient();
  const { kind } = useKinds();
  const people = usePeople(node);
  return (id, on, start = {}) => {
    const known = kind('repository');
    const action = known?.actions.find((one) => one.id === id);
    if (known && action) callAction({ client, kind: known, action, node, people, ...(on && { on: on.id }), start: start as NonNullable<Parameters<typeof callAction>[0]['start']> });
  };
}

export function Releases({ node }: { node: Entry }) {
  const client = useClient();
  const act = useAct(node);
  const { records } = useRecords(node.ref, { kind: 'release', sort: [{ field: 'at', down: true }], limit: 100 });
  const { records: files } = useRecords(node.ref, { kind: 'release_file', limit: 1000 });
  const not = () => (node.level === 'read' ? 'Needs Write' : undefined);
  const acts: Acts<Line> = [
    { id: 'release.edit', label: 'Edit', icon: Pencil, not, does: ({ record }) => act('change_release', record, record.fields) },
    { id: 'release.file', label: 'Add a file', icon: Plus, not, does: ({ record }) => act('add_release_file', record) },
    '-',
    { id: 'release.remove', label: 'Remove', icon: Trash2, not, does: ({ record }) => act('remove_release', record) },
  ];
  const get = (file: NodeRecord) => download(client.wire.address({ ref: refToRecord(node.ref, 'release_file', file.id), blob: words(file.fields.file) }, { download: true }), words(file.fields.name));
  return (
    <Section title="Releases" act={<Act plain do={{ label: 'New release', icon: Plus, not, does: () => act('make_release') }} />}>
      {records.length === 0 ? <Text quiet>None yet. A release is a tag with a page, and files to download.</Text> : (
        <List
          label="Releases" acts={acts}
          rows={records.map((record): Line => ({
            record, id: record.id, name: words(record.fields.title), aside: words(record.fields.tag), icon: Package,
            note: record.fields.draft === true ? 'Not out yet' : record.fields.early === true ? 'Not for everyone yet' : undefined,
            end: <Ago at={Number(record.fields.at ?? 0)} />,
          }))}
          unfold={({ record }) => {
            const own = files.filter((one) => one.fields.release === record.id);
            return (
              <>
                {words(record.fields.text) ? <Prose text={words(record.fields.text)} /> : <Text quiet>Nothing is written about it.</Text>}
                {own.length > 0 && <ActRow>{own.map((file) => <Act key={file.id} do={{ label: words(file.fields.name), icon: Download, does: () => get(file) }} />)}</ActRow>}
              </>
            );
          }}
        />
      )}
    </Section>
  );
}

export function Rules({ node }: { node: Entry }) {
  const act = useAct(node);
  const { records } = useRecords(node.ref, { kind: 'rule', limit: 100 });
  const rules = useMemo(() => records.map((record): { record: NodeRecord; rule: Rule } => ({ record, rule: ruleOf(record) })), [records]);
  const not = () => (node.level === 'admin' ? undefined : 'Needs Admin');
  const acts: Acts<Line> = [
    { id: 'rule.edit', label: 'Change', icon: Pencil, not, does: ({ record }) => act('change_rule', record, record.fields) },
    '-',
    { id: 'rule.remove', label: 'Stop protecting', icon: Trash2, not, does: ({ record }) => act('remove_rule', record) },
  ];
  return (
    <Section title="Protected" act={<Act plain do={{ label: 'Protect branches', icon: Plus, not, does: () => act('add_rule') }} />}>
      {rules.length === 0 ? <Text quiet>Nothing is. Whoever has Write can change every branch.</Text>
        : <List label="Protected" acts={acts} rows={rules.map(({ record, rule }): Line => ({ record, id: record.id, name: rule.branches, icon: Shield, note: saysRule(rule) }))} />}
    </Section>
  );
}

/** Nothing where there is no copy: the menu has the way to begin one. */
export function Copied({ node }: { node: Entry }) {
  const act = useAct(node);
  const { records: [mirror] } = useRecords(node.ref, { kind: 'mirror', limit: 1 });
  if (!mirror) return null;
  const state = words(mirror.fields.state);
  const not = () => (node.level === 'admin' ? undefined : 'Needs Admin');
  const acts: Acts<Row> = [
    { id: 'mirror.edit', label: 'Change', icon: Pencil, not, does: () => act('set_mirror', undefined, { address: mirror.fields.address, user: mirror.fields.user }) },
    '-',
    { id: 'mirror.remove', label: 'Stop copying', icon: Trash2, not, does: () => act('remove_mirror') },
  ];
  return (
    <Section title="Copied to">
      <List
        label="Copied to" acts={acts}
        rows={[{
          id: 'mirror', name: words(mirror.fields.address), icon: RefreshCw,
          note: words(mirror.fields.why) || undefined,
          end: state === 'fine' ? <Ago at={Number(mirror.fields.at ?? 0)} /> : state ? <Status live={{ tone: 'attention', text: 'Not in step' }} /> : <Tag>Begins now</Tag>,
        }]}
      />
    </Section>
  );
}
