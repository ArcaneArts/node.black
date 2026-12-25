// Connecting an address, to an inbox that is there or to a new one.

import { type Client, type Entry, type NodeRecord, refOf } from '@node-black/client';
import { Dialog, type Field, Form, say, show, Text, type Values } from '@node-black/ui';
import { givenOf, PARTS, startOf, wrongIn } from './given.ts';

const typed = (values: Values) => values.servers === true;

const FIELDS: Field[] = [
  { id: 'address', name: 'Address', holds: 'text', required: true, example: 'sam@example.org' },
  { id: 'password', name: 'Password', holds: 'secret', required: true, help: 'Many providers want one made for a single app, from their security settings.' },
  { id: 'name', name: 'Your name', holds: 'text' },
  { id: 'servers', name: 'Type in the servers', holds: 'bool', help: 'They are usually found by themselves.' },
  ...PARTS.flatMap((one): Field[] => {
    const name = one === 'imap' ? 'Incoming' : 'Outgoing';
    return [
      { id: `${one}_host`, name: `${name} server`, holds: 'text', example: `${one}.example.org`, when: typed },
      { id: `${one}_port`, name: `${name} port`, holds: 'number', when: typed },
      { id: `${one}_tls`, name: `${name} protection`, holds: { one_of: ['always', 'later', 'never'] }, options: { always: { name: 'TLS' }, later: { name: 'STARTTLS' }, never: { name: 'None' } }, when: typed },
    ];
  }),
];

/** Asks for an address and its password. Without an inbox it makes one, in the
 * folder of whoever asks, where only they see it until they share it. */
export function askConnect({ client, inbox, account }: { client: Client; inbox?: Entry; account?: NodeRecord | undefined }): void {
  // One that was made for a password that turned out to be wrong is used again.
  let made: string | undefined;
  show((close) => {
    const leave = () => {
      if (made) client.do('trash', { ref: made }, { quiet: true }).done.catch(() => {});
      close();
    };
    return (
      <Dialog title={account ? 'Sign in again' : inbox ? 'Connect an address' : 'Connect an inbox'} stays onClose={leave}>
        <Form
          fields={FIELDS} start={startOf(account)} does="Connect" onCancel={leave}
          onSave={async (values) => {
            try {
              const address = String(values.address).trim();
              if (!inbox) made ??= (await client.do('create', { in: refOf(client.me), name: address, kind: 'inbox', rename: true }, { quiet: true }).done).entry.ref;
              const it = client.do('call', { ref: inbox?.ref ?? made ?? '', action: 'connect', input: givenOf(values) }, { quiet: true });
              await it.done;
              made = undefined;
              close();
              say('Connected. Mail is on its way.', inbox && it.undo);
              return undefined;
            } catch (e) {
              return wrongIn(e, FIELDS, values);
            }
          }}
        >
          {inbox ? null : <Text quiet>It goes in your own folder. Only you see it until you share it.</Text>}
        </Form>
      </Dialog>
    );
  });
}
