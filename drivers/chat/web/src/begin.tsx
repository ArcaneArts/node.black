// Starting to talk: a message to somebody, and a new channel.

import { pickFolder, useKinds } from '@node-black/app';
import { type Answer, type Client, type Entry, pathOf, Problem, refOf, refToRecord } from '@node-black/client';
import { Act, ActRow, Dialog, Find, Form, type Lead, List, listed, Nothing, PickPerson, show, Text } from '@node-black/ui';
import { useState } from 'react';
import { listOf, type Talk, withPeople } from './list.ts';

const FOLDER = 'Messages';

/** Where somebody's own conversations are. The folder is limited, so whoever they
 * share their own folder with does not come into it. */
async function ownFolder(client: Client): Promise<string> {
  const mine = await client.ask('get', { ref: refOf(client.me) });
  try {
    return (await client.ask('get', { ref: `${pathOf(mine)}/${FOLDER}` })).ref;
  } catch (e) {
    if (!(e instanceof Problem) || e.wrong.error !== 'not_found') throw e;
  }
  const { entry } = await client.do('create', { in: mine.ref, name: FOLDER, kind: 'folder' }).done;
  await client.do('limit', { ref: entry.ref, on: true }).done;
  return entry.ref;
}

/** The conversation with exactly these people, asked for right now. What is drawn
 * may not know yet who is in one, such as right after it was started or while the
 * app is still loading, and then there would be two. */
async function find(client: Client, people: readonly string[]): Promise<string | undefined> {
  const wanted = new Set([...people, client.me]);
  let after: string | null = null;
  do {
    const page: Answer<'find'> = await client.ask('find', { kind: 'direct', after });
    const found = await Promise.all(page.items.filter((one) => one.level !== null).map(async ({ ref }) => {
      const about = await client.ask('get_record', { ref: refToRecord(ref, 'about', 'about') }).catch((e: unknown) => {
        // Gone in the meantime. Anything else has to be known.
        if (e instanceof Problem) return undefined;
        throw e;
      });
      const those = about?.record.fields.people;
      return Array.isArray(those) && new Set(those).size === wanted.size && those.every((one) => wanted.has(String(one))) ? ref : undefined;
    }));
    const had = found.find((one) => one !== undefined);
    if (had) return had;
    after = page.next;
  } while (after !== null);
  return undefined;
}

/** It is only made if there is none. */
async function talkWith(client: Client, talks: readonly Talk[], people: readonly string[], nameOf: (id: string) => string): Promise<string> {
  const had = withPeople(talks, people)?.node.ref ?? (await find(client, people));
  if (had) return had;
  const folder = await ownFolder(client);
  const { entry } = await client.do('create', { in: folder, name: people.map(nameOf).join(', ').slice(0, 80) || 'Notes', kind: 'direct', rename: true, input: { people } }).done;
  try {
    for (const user of people) await client.do('share', { ref: entry.ref, user, level: 'write' }).done;
  } catch (e) {
    // Nobody should write to people who cannot read it.
    client.do('trash', { ref: entry.ref }, { quiet: true });
    throw e;
  }
  return entry.ref;
}

export interface Begin {
  client: Client;
  talks: readonly Talk[];
  /** The IDs of everyone here. */
  people: readonly string[];
  nameOf: (id: string) => string;
  onOpen: (ref: string) => void;
}

export function askWhom(all: Begin): void {
  show((close) => <Whom {...all} onClose={close} />);
}

function Whom({ client, talks, people, nameOf, onOpen, onClose }: Begin & { onClose: () => void }) {
  const [to, setTo] = useState<readonly string[]>([]);
  const [busy, setBusy] = useState(false);
  const open = () => {
    if (busy || to.length === 0) return;
    setBusy(true);
    // The app has already said what went wrong. The names stay for another try.
    talkWith(client, talks, to, nameOf).then((ref) => { onClose(); onOpen(ref); }, () => setBusy(false));
  };
  return (
    <Dialog title={to.length === 0 ? 'New message' : `To ${listed(to.map(nameOf))}`} onClose={onClose} foot={<ActRow><Act main busy={busy} do={{ label: 'Write', not: () => (to.length === 0 ? 'Pick somebody first' : undefined), does: open }} /></ActRow>}>
      <PickPerson label="People" people={people.filter((id) => id !== client.me)} value={to} several onPick={setTo} onDone={open} />
    </Dialog>
  );
}

/** Where something goes that was shared from another app. */
export function askWhere(all: { talks: readonly Talk[]; lead: (talk: Talk) => Lead; onPick: (ref: string) => void; onOther: () => void }): void {
  show((close) => <Where {...all} onClose={close} />);
}

function Where({ talks, lead, onPick, onOther, onClose }: { talks: readonly Talk[]; lead: (talk: Talk) => Lead; onPick: (ref: string) => void; onOther: () => void; onClose: () => void }) {
  const [text, setText] = useState('');
  const like = text.trim().toLowerCase();
  const open = listOf(talks).map(({ talk }) => talk).filter((one) => (one.node.level === 'write' || one.node.level === 'admin') && one.full.toLowerCase().includes(like));
  return (
    <Dialog title="Send to" onClose={onClose} foot={<ActRow><Act do={{ label: 'Somebody else', does: () => { onClose(); onOther(); } }} /></ActRow>}>
      <Find label="Find a conversation" value={text} onFind={setText} />
      {open.length === 0 ? <Nothing title="Nothing found">Try fewer letters, or write to somebody else.</Nothing>
        : <List label="Conversations" few={8} onOpen={(one) => { onClose(); onPick(one.id); }} rows={open.map((one) => ({ id: one.node.ref, name: one.full, ...lead(one) }))} />}
    </Dialog>
  );
}

export function askChannel(all: { client: Client; top: string | undefined; folder: Entry | undefined; onOpen: (ref: string) => void }): void {
  show((close) => <NewChannel {...all} onClose={close} />);
}

function NewChannel({ client, top, folder, onOpen, onClose }: { client: Client; top: string | undefined; folder: Entry | undefined; onOpen: (ref: string) => void; onClose: () => void }) {
  const { leadOf } = useKinds();
  const [seen, setSeen] = useState<ReadonlyMap<string, Entry>>(new Map(folder ? [[folder.ref, folder]] : []));
  return (
    <Dialog title="New channel" stays onClose={onClose}>
      <Text quiet>Whoever can open the folder is in the channel.</Text>
      <Form
        does="Make the channel" onCancel={onClose} start={{ folder: folder?.ref }}
        fields={[
          { id: 'name', name: 'Name', holds: 'text', required: true, example: 'harbor' },
          {
            id: 'folder', name: 'Folder', holds: 'node', required: true,
            pick: (done) => pickFolder({ client, node: null, leadOf, top: folder?.ref ?? top, title: 'Folder', does: 'Choose', onPick: (to) => { setSeen((now) => new Map(now).set(to.ref, to)); done(to.ref); } }),
            shows: (ref) => { const one = seen.get(ref); return one ? { name: one.name, ...leadOf(one) } : { name: 'A folder' }; },
          },
        ]}
        onSave={async ({ name, folder: into }) => {
          const { entry } = await client.do('create', { in: String(into), name: String(name).trim(), kind: 'channel' }, { quiet: true }).done;
          onClose();
          onOpen(entry.ref);
          return undefined;
        }}
      />
    </Dialog>
  );
}
