// Making a table: from a template, or from nothing.

import { go, toRef } from '@node-black/app';
import { type Entry, newId, useClient, useRecords } from '@node-black/client';
import { Dialog, Form, PickOne, say, show } from '@node-black/ui';
import { useMemo, useState } from 'react';
import { addRow } from './change.ts';
import { readField } from './model.ts';
import { usePeople } from './people.ts';
import { QuickAdd } from './quick-add.tsx';

export const TEMPLATES: Readonly<Record<string, { name: string; note: string; called: string }>> = {
  tasks: { name: 'Tasks', note: 'Who does what, and by when', called: 'tasks' },
  bugs: { name: 'Bugs', note: 'What is broken, how bad, and who fixes it', called: 'bugs' },
  content: { name: 'Content', note: 'What gets published, where and when', called: 'content' },
  contacts: { name: 'Contacts', note: 'People outside, and how to reach them', called: 'contacts' },
  empty: { name: 'Empty', note: 'One column, and the rest is yours', called: 'new table' },
};

export const newTable = (folder: Pick<Entry, 'ref' | 'name'>): void => { show((close) => <NewTable folder={folder} onClose={close} />); };
function NewTable({ folder, onClose }: { folder: Pick<Entry, 'ref' | 'name'>; onClose: () => void }) {
  const client = useClient();
  return (
    <Dialog title="New table" stays onClose={onClose}>
      <Form
        fields={[
          { id: 'template', name: 'Start with', holds: { one_of: Object.keys(TEMPLATES) }, required: true, options: TEMPLATES },
          { id: 'name', name: 'Name', holds: 'text', help: `It goes into ${folder.name}.` },
        ]}
        start={{ template: 'tasks' }} does="Make the table" onCancel={onClose}
        onSave={async ({ template, name }) => {
          const wanted = String(template);
          const it = client.do('create', { in: folder.ref, name: String(name ?? '').trim() || TEMPLATES[wanted]!.called, kind: 'table', input: { template: wanted }, rename: true }, { quiet: true });
          try {
            const { entry } = await it.done;
            onClose();
            go(toRef(entry.ref));
            say(`${entry.name} is in ${folder.name}`, it.undo);
          } catch (e) {
            return { name: e instanceof Error ? e.message : String(e) };
          }
          return undefined;
        }}
      />
    </Dialog>
  );
}

const LAST = 'tables-last-list';
/** The list somebody added to last. Only a convenience, so it may be gone. */
const last = {
  get: (): string | null => { try { return localStorage.getItem(LAST); } catch { return null; } },
  set: (ref: string) => { try { localStorage.setItem(LAST, ref); } catch { /* a private window */ } },
};

/** A task in one line, into any list. */
export const newTask = (lists: readonly Entry[]): void => { show((close) => <NewTask lists={lists} onClose={close} />); };
function NewTask({ lists, onClose }: { lists: readonly Entry[]; onClose: () => void }) {
  const [ref, setRef] = useState(() => lists.find((one) => one.ref === last.get())?.ref ?? lists[0]!.ref);
  const list = lists.find((one) => one.ref === ref) ?? lists[0]!;
  return (
    <Dialog title="New task" onClose={onClose}>
      <PickOne label="List" options={lists.map((one) => ({ id: one.ref, name: one.name, note: one.above.at(-1)?.name }))} value={ref} onPick={(id) => { if (id) { setRef(id as Entry['ref']); last.set(id); } }} />
      <Into key={list.ref} list={list} onClose={onClose} />
    </Dialog>
  );
}
function Into({ list, onClose }: { list: Entry; onClose: () => void }) {
  const client = useClient();
  const { records } = useRecords(list.ref, { kind: 'field', sort: [{ field: 'pos' }] });
  const fields = useMemo(() => records.map((one) => readField(one)).filter((one) => !one.removed), [records]);
  const people = usePeople(list);
  return (
    <QuickAdd
      starts label="What is to do?" fields={fields} people={people.all} now={people.now} onLeave={onClose}
      onAdd={(values) => {
        last.set(list.ref);
        const it = addRow({ client, ref: list.ref, status: fields.find((one) => one.type === 'status') }, { id: newId(), values });
        say(`${String(values.title)} is in ${list.name}`, it.undo);
      }}
    />
  );
}
