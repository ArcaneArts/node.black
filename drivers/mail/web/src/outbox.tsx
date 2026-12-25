// What is on its way out, and what somebody has not finished writing.

import { type Entry, type NodeRecord, useAskAll, useClient, useList } from '@node-black/client';
import { type Acts, List, Nothing, Section, useWords } from '@node-black/ui';
import { Ban, Pencil, RotateCw, Send, Trash2 } from 'lucide-react';
import { NO_SUBJECT, type Out, outOf } from './model.ts';

interface Going { id: string; inbox: Entry; out: Out; name: string }

/** The same in a few words, for a row. */
function shortOut(out: Out, moment: (at: number) => string, name: string): string {
  const by = out.ai ? (out.through ?? out.rule ?? name) : name;
  switch (out.state) {
    case 'waiting': return `${by}, goes out ${moment(out.at)}`;
    case 'sending': case 'sent': return `${by}, on its way`;
    case 'unknown': return 'Not known whether it went out';
    case 'failed': return `Did not go out. ${out.problem ?? ''}`;
    case 'stopped': return `${by}, does not go out by itself`;
    default: {
      const never: never = out.state;
      return never;
    }
  }
}

export function Outbox({ inboxes, onEdit, onDraft }: { inboxes: readonly Entry[]; onEdit: (inbox: Entry, out: Out) => void; onDraft: (inbox: Entry, record: NodeRecord) => void }) {
  const client = useClient();
  const { moment, ago } = useWords();
  const { items: users } = useList('avatars', {});
  const of = (kind: string, by: string) => inboxes.map((one) => ({ ref: one.ref, query: { kind, sort: [{ field: by, down: true }], limit: 100 } }));
  const outs = useAskAll('query', of('outgoing', 'at')).flatMap(({ data }, i) => (data?.items ?? []).map((one): Going => {
    const out = outOf(one);
    return { id: one.id, inbox: inboxes[i] as Entry, out, name: out.subject };
  }));
  const drafts = useAskAll('query', of('draft', 'changed')).flatMap(({ data }, i) => (data?.items ?? []).map((record) => ({ id: record.id, record, inbox: inboxes[i] as Entry, name: String(record.fields.subject || NO_SUBJECT) })));
  const call = (one: { inbox: Entry; id: string }, action: string) => client.do('call', { ref: one.inbox.ref, action, on: one.id, input: {} });
  const not = (one: Going) => (one.inbox.level === 'read' ? 'Needs Write' : undefined);
  const acts: Acts<Going> = [
    { id: 'out.stop', label: 'Do not send', icon: Ban, fits: ({ out }) => out.state === 'waiting', not, does: (one) => { call(one, 'stop'); } },
    { id: 'out.edit', label: 'Change it', icon: Pencil, fits: ({ out }) => out.state !== 'sending', not, does: (one) => onEdit(one.inbox, one.out) },
    { id: 'out.again', label: 'Send again', icon: RotateCw, fits: ({ out }) => ['failed', 'unknown', 'stopped'].includes(out.state), not, does: (one) => { call(one, 'retry'); } },
  ];
  if (outs.length + drafts.length === 0) return <Nothing title="Nothing on its way" icon={Send}>What you send waits here for a moment, and unfinished letters stay here.</Nothing>;
  return (
    <>
      {outs.length > 0 && <Section title="Going out"><List<Going> label="Going out" rows={outs.map((one) => ({ ...one, note: shortOut(one.out, moment, users.find((user) => user.id === one.out.who)?.name ?? one.inbox.name) }))} acts={acts} /></Section>}
      {drafts.length > 0 && <Section title="Drafts"><List label="Drafts" onOpen={(one) => one.does()} rows={drafts.map((one) => ({ ...one, note: `${one.inbox.name}, ${ago(Number(one.record.fields.changed ?? 0))}`, does: () => onDraft(one.inbox, one.record) }))} acts={[{ id: 'draft.drop', label: 'Throw away', icon: Trash2, does: (one) => { call(one, 'drop_draft'); } }]} /></Section>}
    </>
  );
}
