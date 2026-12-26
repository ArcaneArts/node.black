// A new vault. Two things are decided here for good: whether it is encrypted end
// to end, and that one which asks goes on asking.

import { type Auth, go, useAddress, useSetup } from '@node-black/app';
import { type Client, type Entry, newId, type PasskeySecret, Problem, useClient } from '@node-black/client';
import { Dialog, type Field, Form, say, show, Text } from '@node-black/ui';
import { ASKS_PASSKEY, canEncrypt } from './keys.ts';
import { MyKey } from './my-key.ts';
import { beginning } from './sealed.ts';

/** How long nobody is asked again, in seconds. */
export const WITHIN: Readonly<Record<string, { name: string }>> = { 60: { name: 'A minute' }, 300: { name: '5 minutes' }, 900: { name: '15 minutes' }, 3600: { name: 'An hour' } };
export const within = (seconds: number): string => WITHIN[seconds]?.name.toLowerCase() ?? `${Math.round(seconds / 60)} minutes`;

const FIELDS = (can: boolean): Field[] => [
  { id: 'name', name: 'Name', holds: 'text', required: true, example: 'Team', help: 'Whoever has access reads the name, also while it is locked.' },
  { id: 'holds', name: 'What goes in', holds: { one_of: ['all', 'variables'] }, required: true, options: {
    all: { name: 'Passwords and anything else', note: 'Asks who you are' },
    variables: { name: 'Only variables', note: 'Opens without asking' },
  } },
  { id: 'within', name: 'Asks again after', holds: { one_of: Object.keys(WITHIN) }, required: true, options: WITHIN, when: (values) => values.holds === 'all' },
  { id: 'sealed', name: 'Encrypted end to end', holds: 'bool', when: (values) => can && values.holds === 'all', help: 'Whoever runs the server cannot read it, and nobody can restore it if the last key is lost.' },
];

export const newVault = (folder: Pick<Entry, 'ref' | 'name'>): void => { show((close) => <NewVault folder={folder} onClose={close} />); };

/** With a passkey, the key goes behind it from the start. Whoever does not want to
 * use it now has the key in this browser alone, and the vault says so. */
async function askPasskey(auth: Auth | undefined): Promise<PasskeySecret | undefined> {
  if (!auth?.passkeysWork()) return undefined;
  try {
    return (await auth.ways()).passkeys.length > 0 ? await auth.proveWithPasskey(ASKS_PASSKEY) : undefined;
  } catch {
    return undefined;
  }
}

async function make(client: Client, auth: Auth | undefined, folder: string, values: Readonly<Record<string, unknown>>): Promise<{ entry: Entry; undo: () => void }> {
  const id = newId();
  const isSealed = values.sealed === true && values.holds === 'all';
  const input: Record<string, unknown> = values.holds === 'variables' ? { ask: false } : { ask: true, within: Number(values.within) };
  if (isSealed) {
    const identity = await new MyKey(client).find(await askPasskey(auth));
    if (!identity) throw new Error('This browser does not have your key yet. Open a vault here that is encrypted already, and it says how to get it.');
    // The keys belong to this vault and no other, so it has its name before it is
    // made.
    Object.assign(input, { sealed: true, ...(await beginning(`node:${id}`, client.me, identity)) });
  }
  const it = client.do('create', { id, in: folder as Entry['ref'], name: String(values.name).trim(), kind: 'vault', input, rename: true } as never, { quiet: true, waits: false });
  return { entry: (await it.done).entry, undo: it.undo };
}

function NewVault({ folder, onClose }: { folder: Pick<Entry, 'ref' | 'name'>; onClose: () => void }) {
  const client = useClient();
  const { auth } = useSetup();
  const address = useAddress();
  const can = canEncrypt();
  return (
    <Dialog title="New vault" stays onClose={onClose}>
      <Form
        fields={FIELDS(can)} start={{ holds: 'all', within: '60' }} does="Make the vault" onCancel={onClose}
        onSave={async (values) => {
          try {
            const { entry, undo } = await make(client, auth, folder.ref, values);
            onClose();
            go(address(entry, { query: values.sealed === true ? 'new' : '' }));
            say(`${entry.name} is in ${folder.name}`, undo);
            return undefined;
          } catch (e) {
            return { [e instanceof Problem && e.wrong.error === 'bad_input' && e.wrong.field === 'name' ? 'name' : '']: e instanceof Error ? e.message : String(e) };
          }
        }}
      >
        {!can && <Text quiet small>It cannot be encrypted end to end here, because this page is not over HTTPS. Somebody on the way could change it.</Text>}
      </Form>
    </Dialog>
  );
}
