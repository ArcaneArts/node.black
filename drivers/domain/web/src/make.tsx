// A new domain: by its name, from a zone file, or fetched from another server.

import { go, toRef } from '@node-black/app';
import { type Client, type Entry, Problem, useClient } from '@node-black/client';
import { Dialog, type Field, Form, say, show, Text, type Values } from '@node-black/ui';

type Way = 'new' | 'file' | 'copy';
const is = (way: Way) => (values: Values) => values.way === way;

const FIELDS: Field[] = [
  { id: 'name', name: 'Domain', holds: 'text', required: true, example: 'example.org' },
  { id: 'way', name: 'Its records', holds: { one_of: ['new', 'file', 'copy'] }, required: true, options: {
    new: { name: 'Begin with none' },
    file: { name: 'From a zone file', note: 'Where it is looked after now, "Export" gives you one.' },
    copy: { name: 'Fetched from another server', note: 'It is changed there, and this server answers for it as well.' },
  } },
  { id: 'file', name: 'Zone file', holds: 'blob', required: true, when: is('file') },
  { id: 'from', name: 'Address of the other server', holds: 'text', required: true, example: '192.0.2.1', when: is('copy') },
  { id: 'key_name', name: 'Name of the key', holds: 'text', required: true, example: 'second-server', when: is('copy') },
  { id: 'key', name: 'Key', holds: 'secret', required: true, help: 'Both are on the page of the domain over there.', when: is('copy') },
];

export const newDomain = (folder: Pick<Entry, 'ref' | 'name'>): void => { show((close) => <NewDomain folder={folder} onClose={close} />); };

/** What is wrong, beside the field it is about. */
export function wrongIn(e: unknown, fields: readonly { id: string }[]): Record<string, string> {
  if (e instanceof Problem && e.wrong.error === 'bad_input') {
    const { field, why } = e.wrong;
    return { [fields.some((one) => one.id === field) ? field : '']: `${why.charAt(0).toUpperCase()}${why.slice(1)}` };
  }
  return { '': e instanceof Error ? e.message : String(e) };
}

/** Uploads a file, for an action that takes one. */
export const upload = async (client: Client, file: File): Promise<string> => (await client.do('upload', {}, { bytes: file, quiet: true }).done).id;

function NewDomain({ folder, onClose }: { folder: Pick<Entry, 'ref' | 'name'>; onClose: () => void }) {
  const client = useClient();
  return (
    <Dialog title="New domain" stays onClose={onClose}>
      <Form
        fields={FIELDS} start={{ way: 'new' }} does="Add the domain" onCancel={onClose}
        onSave={async (values) => {
          const name = String(values.name).trim();
          try {
            const input = {
              name,
              ...(values.way === 'file' && values.file instanceof File && { file: await upload(client, values.file) }),
              ...(values.way === 'copy' && { from: String(values.from).trim(), key_name: String(values.key_name).trim(), key: String(values.key) }),
            };
            const it = client.do('create', { in: folder.ref, name: name.toLowerCase().replace(/^\w+:\/\/|[/.]+$/g, ''), kind: 'domain', input, rename: true }, { quiet: true });
            const { entry, reply } = await it.done;
            onClose();
            go(values.way === 'new' ? `${toRef(entry.ref)}?show=setup` : toRef(entry.ref));
            const left = (reply as { left?: number } | null)?.left ?? 0;
            say(left > 0 ? `${entry.name} is in ${folder.name}. ${left === 1 ? 'One line' : `${left} lines`} did not fit.` : `${entry.name} is in ${folder.name}`, it.undo);
            return undefined;
          } catch (e) {
            return wrongIn(e, FIELDS);
          }
        }}
      >
        <Text quiet>You keep the domain where you bought it. Here you say what it leads to.</Text>
      </Form>
    </Dialog>
  );
}
