// Making a table: from a template, or from nothing.

import { go, toRef } from '@node-black/app';
import { type Entry, useClient } from '@node-black/client';
import { Dialog, Form, say, show } from '@node-black/ui';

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
