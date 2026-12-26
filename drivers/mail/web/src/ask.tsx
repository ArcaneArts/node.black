// The short questions behind an action: until when, where to, who.

import { addAs, dayOf, useShape } from '@node-black/app';
import { type Client, type Entry, useAskAll, useList } from '@node-black/client';
import { Dialog, Form, List, PickPerson, PickTime, say, show, SomeOf, Act, ActRow } from '@node-black/ui';
import { useMemo, useState } from 'react';
import { sort } from './do.ts';
import type { Folder, Talk } from './model.ts';

const HOUR = 3_600_000;

export function askWhen({ title, quick, onPick }: { title: string; quick: readonly { name: string; at: number }[]; onPick: (at: number) => void }): void {
  show((close) => {
    const pick = (at: number) => { close(); onPick(at); };
    return (
      <Dialog title={title} onClose={close}>
        <List label={title} onOpen={(one) => one.does()} rows={quick.map((one) => ({ id: one.name, name: one.name, does: () => pick(one.at) }))} />
        <PickTime label="Another time" value={null} clock onPick={(at) => { if (at !== null) pick(at); }} />
      </Dialog>
    );
  });
}

export function askFolder({ client, talks, folders }: { client: Client; talks: readonly Talk[]; folders: readonly Folder[] }): void {
  const places = folders.filter((one) => !one.label && !['drafts', 'sent', 'inbox'].includes(one.role));
  show((close) => (
    <Dialog title="Move" onClose={close}>
      <List
        label="Folders" onOpen={(one) => one.does()}
        rows={places.map((one) => ({ id: one.id, name: one.name, does: () => { close(); sort(client, talks, { action: 'move', input: { folder: one.id }, says: `Moved to ${one.name}` }); } }))}
      />
      <NewOne client={client} talks={talks} label={false} onDone={close} />
    </Dialog>
  ));
}

export function askLabels({ client, talks, folders }: { client: Client; talks: readonly Talk[]; folders: readonly Folder[] }): void {
  show((close) => <Labels client={client} talks={talks} folders={folders} onClose={close} />);
}

function Labels({ client, talks, folders, onClose }: { client: Client; talks: readonly Talk[]; folders: readonly Folder[]; onClose: () => void }) {
  const labels = folders.filter((one) => one.label);
  const had = labels.filter((one) => talks.every((talk) => talk.labels.includes(one.id))).map((one) => one.id);
  const [on, setOn] = useState<readonly string[]>(had);
  const save = () => {
    onClose();
    const [add, remove] = [on.filter((one) => !had.includes(one)), had.filter((one) => !on.includes(one))];
    if (add.length + remove.length > 0) sort(client, talks, { action: 'label', input: { add, remove }, says: 'Labels changed' });
  };
  return (
    <Dialog title="Labels" onClose={onClose} foot={labels.length > 0 && <ActRow><Act main do={{ label: 'Save', does: save }} /></ActRow>}>
      {labels.length > 0 && <SomeOf label="Labels" value={on} onPick={setOn} options={labels.map((one) => ({ id: one.id, name: one.name }))} />}
      <NewOne client={client} talks={talks} label onDone={onClose} />
    </Dialog>
  );
}

/** Makes a folder or a label, and uses it at once. */
function NewOne({ client, talks, label, onDone }: { client: Client; talks: readonly Talk[]; label: boolean; onDone: () => void }) {
  const inbox = talks[0]?.inbox;
  return (
    <Form
      fields={[{ id: 'name', name: label ? 'New label' : 'New folder', holds: 'text', required: true }]} does={label ? 'Add label' : 'Add folder'}
      onSave={async ({ name }) => {
        if (!inbox) return undefined;
        const made = await client.do('call', { ref: inbox.ref, action: 'add_folder', input: { name, label } }, { quiet: true }).done;
        const id = String((made.reply as { id?: unknown } | null)?.id ?? '');
        onDone();
        const here = talks.filter((one) => one.inbox.ref === inbox.ref);
        sort(client, here, label ? { action: 'label', input: { add: [id] }, says: `Labelled ${String(name)}` } : { action: 'move', input: { folder: id }, says: `Moved to ${String(name)}` });
        return undefined;
      }}
    />
  );
}

export function askPerson({ client, talks }: { client: Client; talks: readonly Talk[] }): void {
  show((close) => <Assign client={client} talks={talks} onClose={close} />);
}

function Assign({ client, talks, onClose }: { client: Client; talks: readonly Talk[]; onClose: () => void }) {
  const { items: users } = useList('avatars', {});
  const inboxes = useMemo(() => [...new Set(talks.map((one) => one.inbox.ref))], [talks]);
  const access = useAskAll('get_access', inboxes.map((ref) => ({ ref })));
  // Whoever cannot open the inbox could not answer.
  const can = (id: string) => access.every(({ data }) => !data || data.users.some((one) => one.user.id === id));
  const now = talks.length === 1 ? talks[0]?.assigned : undefined;
  const assign = (who?: string) => { onClose(); sort(client, talks, who ? { action: 'assign', input: { who }, says: 'Assigned' } : { action: 'assign', says: 'Assigned to nobody' }); };
  return (
    <Dialog title="Who answers this?" onClose={onClose}>
      <PickPerson label="Assigned to" people={users.map((one) => one.id)} value={now ? [now] : []} why={(id) => (can(id) ? undefined : 'Cannot open this inbox')} onPick={([one]) => { if (one) assign(one); }} onDone={onClose} />
      {talks.some((one) => one.assigned) && <ActRow><Act do={{ label: 'Nobody', does: () => assign() }} /></ActRow>}
    </Dialog>
  );
}

/** Makes a task or an event out of a conversation, in whatever table or calendar
 * fits, with a link back to the mail. */
export function askTurn({ places, ...of }: Omit<TurnOf, 'places' | 'onClose'> & { places: readonly Entry[] }): void {
  const open = places.filter((one) => one.level !== null && one.level !== 'read');
  if (open.length === 0) {
    say(of.into === 'tasks' ? 'There is no list of tasks you can add to' : 'There is no calendar you can add to');
    return;
  }
  show((close) => <Turn {...of} places={open} onClose={close} />);
}

interface TurnOf {
  client: Client;
  talk: Talk;
  into: 'tasks' | 'events';
  /** Where it can go. The first one is picked. */
  places: readonly Entry[];
  /** When an event starts, if nobody says otherwise. */
  start: number;
  /** The message to lead back to. */
  letter: string | undefined;
  onClose: () => void;
}

function Turn({ client, talk, into, places, start, letter, onClose }: TurnOf) {
  const task = into === 'tasks';
  const [at, setAt] = useState(places[0]?.ref);
  const to = places.find((one) => one.ref === at);
  // In a table people make the columns, so each one says itself what it holds.
  const { as, loading } = useShape(to, into);
  const when = as?.fields[task ? 'due' : 'start'] !== undefined;
  const isDay = as?.holds(task ? 'due' : 'start') === 'date';
  const name = task ? 'Due' : 'Starts';
  return (
    <Dialog title={task ? 'Make a task' : 'Make an event'} stays onClose={onClose}>
      <Form
        fields={[
          { id: 'title', name: 'Title', holds: 'text', required: true },
          // Before the time, because it decides whether that is a day.
          { id: 'in', name: 'In', holds: { one_of: places.map((one) => one.ref) }, required: true, options: Object.fromEntries(places.map((one) => [one.ref, { name: one.name }])) },
          { id: 'day', name, holds: 'date', required: !task, when: () => when && isDay },
          { id: 'time', name, holds: 'time', required: !task, when: () => when && !isDay },
        ]}
        start={{ title: talk.subject, in: at ?? null, ...(!task && { time: start, day: dayOf(start) }) }} does={task ? 'Make the task' : 'Make the event'} onCancel={onClose}
        onChange={(values) => setAt(places.find((one) => one.ref === values.in)?.ref)}
        onSave={async ({ title, day, time }) => {
          if (!to || !as) return { in: loading ? 'One moment, this is still being looked at' : 'This cannot hold one' };
          const moment = isDay ? day : time;
          const values = task ? { title, due: moment ?? undefined } : { title, start: moment, end: typeof moment === 'number' ? moment + HOUR : moment };
          const added = await addAs(client, to, into, values, { from: { ref: letter ?? talk.key, name: talk.subject, says: 'From the mail' } });
          if (!added) return { in: 'This cannot hold one' };
          onClose();
          say(`${String(title)} is in ${to.name}`, added.undo);
          return undefined;
        }}
      />
    </Dialog>
  );
}
