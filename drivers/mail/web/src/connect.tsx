// How an inbox gets its address: a new one on a domain that is kept here, or one
// that somebody has elsewhere. For an inbox that is there, or for a new one.

import { go, toApp } from '@node-black/app';
import { type Client, type Entry, type NodeRecord, refOf, useAskAll, useClient, useList } from '@node-black/client';
import { Dialog, type Field, Form, Loading, say, show, Text, type Values } from '@node-black/ui';
import { useEffect, useState } from 'react';
import { givenOf, PARTS, startOf, wrongIn } from './given.ts';
import { type Domain, domainOf, frontOf, inTurn } from './own.ts';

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

/** Asks for the password of an account again, or for another server. */
export function askConnect({ client, inbox, account }: { client: Client; inbox: Entry; account: NodeRecord }): void {
  show((close) => (
    <Dialog title="Sign in again" stays onClose={close}>
      <Form
        fields={FIELDS} start={startOf(account)} does="Connect" onCancel={close}
        onSave={async (values) => {
          try {
            const it = client.do('call', { ref: inbox.ref, action: 'connect', input: givenOf(values) }, { quiet: true });
            await it.done;
            close();
            say('Connected. Mail is on its way.', it.undo);
            return undefined;
          } catch (e) {
            return wrongIn(e, FIELDS, values);
          }
        }}
      />
    </Dialog>
  ));
}

/** Asks how an inbox gets its address. Without an inbox it makes one, in `folder`
 * or in the folder of whoever asks. */
export const askAddress = (of: { inbox?: Entry; folder?: Pick<Entry, 'ref' | 'name'> }): void => { show((close) => <NewAddress {...of} onClose={close} />); };

const isOwn = (values: Values) => values.way === 'own';
const isElsewhere = (values: Values) => values.way === 'elsewhere';

/** The domains somebody may add an address to. */
export function useDomains(): { domains: readonly Domain[]; loading: boolean } {
  const { items, loading } = useList('find', { shape: 'domains' });
  const nodes = items.filter((one) => one.level === 'write' || one.level === 'admin');
  const answers = useAskAll('call', nodes.map((one) => ({ ref: one.ref, action: 'mail', input: {} })));
  return { domains: inTurn(nodes.map((one, i) => domainOf(one, answers[i]?.data?.reply))), loading: loading || answers.some((one) => one.loading) };
}

function NewAddress({ inbox, folder, onClose }: { inbox?: Entry; folder?: Pick<Entry, 'ref' | 'name'>; onClose: () => void }) {
  const client = useClient();
  const { domains, loading } = useDomains();
  // Only the first time. The list is asked for again once the inbox is made, and what
  // somebody typed has to stay.
  const [ready, setReady] = useState(false);
  useEffect(() => { if (!loading) setReady(true); }, [loading]);
  const none = domains.length === 0;
  const own: Field[] = [
    { id: 'front', name: 'Address', holds: 'text', required: true, example: 'hello', help: 'What stands in front of the @.', when: isOwn },
    { id: 'domain', name: 'Domain', holds: { one_of: domains.map((one) => one.ref) }, options: Object.fromEntries(domains.map((one) => [one.ref, { name: `@${one.name}` }])), required: true, when: isOwn },
  ];
  const fields: Field[] = [
    { id: 'way', name: 'Which address', holds: { one_of: ['own', 'elsewhere'] }, required: true, options: {
      own: { name: 'A new one on a domain here', note: none ? undefined : 'Mail comes straight to this server', ...(none && { not: 'There is no domain here yet. Add one with New, then Domain.' }) },
      elsewhere: { name: 'One I have elsewhere', note: 'From Google, Fastmail or your company' },
    } },
    ...own,
    ...FIELDS.map((one): Field => ({ ...one, when: (values) => isElsewhere(values) && (one.when?.(values) ?? true) })),
  ];
  // One that was made for something that turned out to be wrong is used again.
  const [made, setMade] = useState<{ ref: string; name: string }>();
  const leave = () => {
    if (made) client.do('trash', { ref: made.ref }, { quiet: true }).done.catch(() => {});
    onClose();
  };
  const into = folder?.ref ?? refOf(client.me);
  const make = async (name: string): Promise<string> => {
    if (inbox) return inbox.ref;
    if (made) {
      // It is called what the address is, and that is another one now.
      if (made.name !== name) await client.do('move', { ref: made.ref, name, rename: true }, { quiet: true }).done;
      setMade({ ref: made.ref, name });
      return made.ref;
    }
    const { entry } = await client.do('create', { in: into, name, kind: 'inbox', rename: true }, { quiet: true }).done;
    setMade({ ref: entry.ref, name });
    return entry.ref;
  };
  if (!ready) return <Dialog title="New inbox" onClose={onClose}><Loading /></Dialog>;
  return (
    <Dialog title={inbox ? 'Add an address' : 'New inbox'} stays onClose={leave}>
      <Form
        fields={fields} start={{ way: none ? 'elsewhere' : 'own', domain: domains[0]?.ref }} does={inbox ? 'Add the address' : 'Make the inbox'} onCancel={leave}
        onSave={async (values) => {
          const domain = domains.find((one) => one.ref === values.domain);
          try {
            if (isOwn(values) && domain) {
              const front = frontOf(String(values.front), domain.name);
              const address = `${front}@${domain.name}`;
              const ref = await make(address);
              const { reply } = await client.do('call', { ref: domain.ref, action: 'add_address', input: { name: front, to: ref } }, { quiet: true }).done;
              // It looks by itself every minute, and nobody wants to wait for that.
              await client.do('call', { ref, action: 'check_now', input: {} }, { quiet: true }).done;
              onClose();
              if (!inbox) go(`${toApp('mail', 'inbox')}?open=${encodeURIComponent(ref)}`);
              const missing = (reply as { records_missing?: number }).records_missing ?? 0;
              say(missing > 0 ? `${address} is here. The page of ${domain.name} says what is left until others find it.` : `${address} is here`);
            } else {
              const address = String(values.address).trim();
              const ref = await make(address);
              const it = client.do('call', { ref, action: 'connect', input: givenOf(values) }, { quiet: true });
              await it.done;
              onClose();
              say('Connected. Mail is on its way.', inbox && it.undo);
            }
            return undefined;
          } catch (e) {
            const wrong = wrongIn(e, FIELDS, values);
            // The domain calls it by its name, and here it is the front of an address.
            return isOwn(values) && wrong.name ? { front: wrong.name } : wrong;
          }
        }}
      >
        {!inbox && <Text quiet>{folder ? `It goes in ${folder.name}. Everybody who can open that sees its mail.` : 'It goes in your own folder. Only you see it until you share it.'}</Text>}
      </Form>
    </Dialog>
  );
}
