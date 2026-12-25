// Invitations for people elsewhere wait in the calendar until somebody sends
// them from an inbox.

import { type Client, type Entry, type NodeRecord, useAskAll, useClient, useList } from '@node-black/client';
import { Act, ActRow, Dialog, List, Loading, Nothing, PickOne, say, show, Strip, Text } from '@node-black/ui';
import { MailX, Send } from 'lucide-react';
import { type ReactNode, useMemo, useState } from 'react';
import type { AnswerTo } from './types.ts';

interface Letter {
  calendar: Entry;
  record: NodeRecord;
}
interface Sender {
  inbox: Entry;
  address: string;
  name: string;
}

/** The ones that whoever looks has written. Those of others are theirs to
 * send, since the answers come back to them. */
function useLetters(calendars: readonly Entry[]): readonly Letter[] {
  const { me } = useClient();
  const asked = useAskAll('query', useMemo(() => calendars.map((one) => ({ ref: one.ref, query: { kind: 'letter', limit: 100 } })), [calendars]));
  return calendars.flatMap((calendar, i) => (asked[i]?.data?.items ?? []).filter((one) => one.fields.by === me).map((record) => ({ calendar, record })));
}

/** Says that some wait, and leads to sending them. */
export function useWaiting(calendars: readonly Entry[]): ReactNode {
  const letters = useLetters(calendars);
  if (letters.length === 0) return null;
  return (
    <Strip
      title={`${letters.length} ${letters.length === 1 ? 'invitation has' : 'invitations have'} not gone out yet.`}
      act={{ label: 'Send', does: () => show((close) => <SendLetters calendars={calendars} onClose={close} />) }}
    >They need an inbox to go out from.</Strip>
  );
}

function SendLetters({ calendars, onClose }: { calendars: readonly Entry[]; onClose: () => void }) {
  const client = useClient();
  const letters = useLetters(calendars);
  const { items, loading } = useList('find', { kind: 'inbox' });
  const inboxes = useMemo(() => items.filter((one) => one.level === 'write' || one.level === 'admin'), [items]);
  const identities = useAskAll('query', useMemo(() => inboxes.map((one) => ({ ref: one.ref, query: { kind: 'identity', limit: 20 } })), [inboxes]));
  const senders = inboxes.flatMap((inbox, i) => (identities[i]?.data?.items ?? []).map(({ fields }): Sender => ({ inbox, address: String(fields.address), name: typeof fields.name === 'string' ? fields.name : '' })));
  const [picked, setPicked] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const from = senders.find((one) => one.address === picked) ?? senders[0];
  const send = async () => {
    if (!from) return;
    setBusy(true);
    let gone = 0;
    try {
      for (const letter of letters) {
        await sendOne(client, letter, from);
        gone += 1;
      }
      say(gone === 1 ? 'The invitation is on its way' : `${gone} invitations are on their way`);
      onClose();
    } catch (e) {
      // What went out is off the list, and the rest still waits.
      say(e instanceof Error ? e.message : String(e));
      setBusy(false);
    }
  };
  return (
    <Dialog title="Send invitations" onClose={onClose} foot={from && <ActRow><Act main do={{ label: 'Send', icon: Send, not: () => (busy ? 'They are going out' : undefined), does: () => void send() }} /></ActRow>}>
      {loading || identities.some((one) => one.loading) ? <Loading /> : !from ? <Nothing title="No inbox to send from" icon={MailX}>Connect one in Mail, and they can go out from there.</Nothing> : (
        <>
          <PickOne label="From" value={from.address} onPick={setPicked} options={senders.map((one) => ({ id: one.address, name: one.address }))} />
          <List
            label="Invitations" rows={letters.map(({ calendar, record }) => ({ id: `${calendar.ref}#${record.id}`, name: String(record.fields.title), note: (record.fields.to as string[]).join(', ') }))}
            acts={[{ id: 'letter.drop', label: 'Do not send', icon: MailX, does: (row) => { const one = letters.find(({ calendar, record }) => row.id === `${calendar.ref}#${record.id}`); if (one) done(client, one); } }]}
          />
          <Text quiet>Answers come back to this address.</Text>
        </>
      )}
    </Dialog>
  );
}

/** Takes it off the list. */
const done = (client: Client, { calendar, record }: Letter) => client.do('call', { ref: calendar.ref, action: 'sent', on: record.id, input: {} }, {
  waits: true,
  guess: (op, input, was) => (op === 'query' && 'query' in input && input.query?.kind === 'letter' && input.ref === calendar.ref ? { ...was, items: (was as { items: NodeRecord[] }).items.filter((one) => one.id !== record.id) } : was),
});

async function sendOne(client: Client, letter: Letter, from: Sender): Promise<void> {
  const { calendar, record } = letter;
  const { reply } = await client.ask('call', { ref: calendar.ref, action: 'envelope', on: record.id, input: { address: from.address, ...(from.name && { name: from.name }) } });
  const { to, subject, text, file } = reply as AnswerTo['envelope'];
  const blob = await client.do('upload', { label: 'attachments' }, { bytes: new Blob([file], { type: 'text/calendar' }), quiet: true }).done;
  await client.do('call', { ref: from.inbox.ref, action: 'send', input: { from: from.address, to, subject, text, invite: blob.id } }, { quiet: true }).done;
  await done(client, letter).done;
}
