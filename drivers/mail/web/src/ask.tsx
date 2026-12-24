// The short questions behind an action: until when, where to, who.

import { type Entry, newId, type Client, type NodeRecord } from '@node-black/client';
import { Dialog, Form, List, PickPerson, PickTime, say, show, SomeOf, Act, ActRow, type Words } from '@node-black/ui';
import { useState } from 'react';
import { sort } from './do.ts';
import type { Folder, Talk } from './model.ts';

const HOUR = 3_600_000;

/** The moments people mean: this evening, tomorrow, the weekend, next week. */
export function soon(now: number, at: (day: number, hour: number) => number): { name: string; at: number }[] {
  // `at` gives an hour of today plus so many days, on the clock on the wall.
  const weekday = new Date(at(0, 12)).getUTCDay();
  const until = (day: number) => ((day - weekday + 7) % 7) || 7;
  const all = [
    { name: 'In 2 hours', at: now + 2 * HOUR },
    { name: 'This evening', at: at(0, 18) },
    { name: 'Tomorrow', at: at(1, 8) },
    { name: 'On the weekend', at: at(until(6), 9) },
    { name: 'Next week', at: at(until(1), 8) },
  ];
  return all.filter((one) => one.at > now + HOUR / 2);
}

/** Hours on the clock of this person. */
export const clockAt = (words: Words, now: number) => (day: number, hour: number): number => {
  // From noon, a day more is the next day even where the clocks change.
  const midnight = words.midnight(words.midnight(now) + 12 * HOUR + day * 24 * HOUR);
  return midnight + hour * HOUR;
};

export function askWhen({ title, quick, onPick }: { title: string; quick: readonly { name: string; at: number }[]; onPick: (at: number) => void }): void {
  show((close) => {
    const pick = (at: number) => { close(); onPick(at); };
    return (
      <Dialog title={title} onClose={close}>
        <List label={title} rows={quick.map((one) => ({ id: one.name, name: one.name, onOpen: () => pick(one.at) }))} />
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
        label="Folders"
        rows={places.map((one) => ({ id: one.id, name: one.name, onOpen: () => { close(); sort(client, talks, { action: 'move', input: { folder: one.id }, says: `Moved to ${one.name}` }); } }))}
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

export function askPerson({ client, talks, people }: { client: Client; talks: readonly Talk[]; people: readonly string[] }): void {
  const now = talks.length === 1 ? talks[0]?.assigned : undefined;
  show((close) => (
    <Dialog title="Who answers this?" onClose={close}>
      <PickPerson label="Assigned to" people={people} value={now ? [now] : []} onPick={([one]) => { close(); sort(client, talks, one ? { action: 'assign', input: { who: one }, says: 'Assigned' } : { action: 'assign', says: 'Assigned to nobody' }); }} />
    </Dialog>
  ));
}

/** Makes a task or an event out of a conversation, in whatever table or calendar
 * fits, with a link back to the mail. */
export function askTurn({ client, talk, into, places, shape, start, letter }: {
  client: Client;
  talk: Talk;
  into: 'tasks' | 'events';
  places: readonly Entry[];
  /** Which of its fields is which, by kind. */
  shape: (kind: string) => { record: string; fields: Readonly<Record<string, string>> } | undefined;
  start: number;
  /** The message to lead back to. */
  letter: string | undefined;
}): void {
  const task = into === 'tasks';
  const open = places.filter((one) => one.level !== null && one.level !== 'read' && shape(one.kind));
  if (open.length === 0) {
    say(task ? 'There is no list of tasks you can add to' : 'There is no calendar you can add to');
    return;
  }
  show((close) => (
    <Dialog title={task ? 'Make a task' : 'Make an event'} stays onClose={close}>
      <Form
        fields={[
          { id: 'title', name: 'Title', holds: 'text', required: true },
          { id: 'when', name: task ? 'Due' : 'Starts', holds: 'time', required: !task },
          { id: 'in', name: 'In', holds: { one_of: open.map((one) => one.ref) }, required: true, options: Object.fromEntries(open.map((one) => [one.ref, { name: one.name }])) },
        ]}
        start={{ title: talk.subject, in: open[0]?.ref ?? null, ...(!task && { when: start }) }} does={task ? 'Make the task' : 'Make the event'} onCancel={close}
        onSave={async (values) => {
          const to = open.find((one) => one.ref === values.in);
          const as = to && shape(to.kind);
          if (!to || !as) return { in: 'This cannot hold one' };
          const fields: Record<string, unknown> = {};
          const put = (name: string, value: unknown) => {
            const field = as.fields[name];
            if (field && value !== undefined && value !== null) fields[field] = value;
          };
          put('title', values.title);
          if (task) { put('done', false); put('due', values.when); } else { put('start', values.when); put('end', Number(values.when) + HOUR); }
          const record: NodeRecord = { kind: as.record, id: newId(), fields };
          const it = client.do('merge', { ref: to.ref, base: to.inside ?? 0, changes: [{ put: record }] }, { quiet: true });
          await it.done;
          // The way back. It is a comment, because every kind of record has those.
          const back = letter ?? talk.key;
          client.do('comment', { ref: `${to.ref}#${as.record}/${record.id}`, text: `From the mail [${talk.subject.replace(/[[\]]/g, '')}](${back})` }, { quiet: true }).done.catch(() => {});
          close();
          say(`${String(values.title)} is in ${to.name}`, it.undo);
          return undefined;
        }}
      />
    </Dialog>
  ));
}
