// Everything between a domain that was bought somewhere and the world finding it
// here: where this server is, that it answers, and what to enter at the
// registrar. Below it, a second server that answers as well.

import { type Entry, type NodeRecord, useClient, useRecords } from '@node-black/client';
import { Act, ActRow, Ago, Code, Copy, Dialog, type Field, Form, List, say, Section, show, Status, Strong, Text, type Values } from '@node-black/ui';
import { Pencil, Plus, RotateCw, Trash2 } from 'lucide-react';
import { useState } from 'react';
import { wrongIn } from './make.tsx';
import { addressesOf, forOthers, type Hints, isInside, type NameServer, newKey, onlyHere, SAYS, SAYS_SERVER, seenOf, text } from './model.ts';
import { whyNot } from './screen.tsx';

const ADDRESSES: Field[] = [
  { id: 'ipv4', name: 'IPv4 address', holds: 'text', example: '192.0.2.1' },
  { id: 'ipv6', name: 'IPv6 address', holds: 'text', example: '2001:db8::1' },
];

export function Setup({ node, name, domain, servers, said }: { node: Entry; name: string; domain: NodeRecord | undefined; servers: readonly NameServer[]; said: Hints | undefined }) {
  const client = useClient();
  const { records: readers } = useRecords(node.ref, { kind: 'reader', limit: 50 });
  const [looking, setLooking] = useState(false);
  const from = text(domain, 'from');
  const [can, admin] = [node.level !== 'read', node.level === 'admin'];
  const needsWrite = () => (can ? undefined : 'Needs Write');
  const needsAdmin = () => (admin ? undefined : 'Needs Admin');
  const seen = seenOf(domain);
  const at = said?.answers_at ?? null;
  const hintOf = (id: string) => { const hint = said?.servers.find((one) => one.on === id); return hint?.id === 'no_address' ? 'Its address is missing' : hint?.why; };
  const without = servers.filter((one) => isInside(one.host, name) && addressesOf(one).length === 0);

  const ask = (title: string, fields: Field[], start: Values, does: string, save: (values: Values) => Promise<void>, about?: string) => show((close) => (
    <Dialog title={title} stays={fields.length > 1} onClose={close}>
      <Form
        fields={fields} start={start} does={does} onCancel={close}
        onSave={async (values) => { try { await save(values); close(); return undefined; } catch (e) { return wrongIn(e, fields); } }}
      >{about && <Text quiet>{about}</Text>}</Form>
    </Dialog>
  ));
  const saveServers = (all: readonly { id?: string; host: string }[]) => async (values: Values) => {
    const calls = all.map((one) => ({ action: 'save_server', input: { ...one, ...(typeof values.host === 'string' && { host: values.host }), ipv4: values.ipv4 || null, ipv6: values.ipv6 || null } }));
    const it = client.do('call_all', { ref: node.ref, calls }, { quiet: true });
    await it.done;
    say('Saved', it.undo);
  };
  const where = () => ask('Where is this server?', ADDRESSES, {}, 'Save', saveServers(without.map(({ id, host }) => ({ id, host }))), 'The address the world reaches it at, for all of these names. Your provider shows it. One is enough.');
  const change = (one?: NameServer) => ask(one ? 'Change a name server' : 'Add a name server', [{ id: 'host', name: 'Name', holds: 'text', required: true, example: `ns3.${name}` }, ...ADDRESSES], one ? { ...one } : {}, 'Save', saveServers([{ ...(one && { id: one.id }), host: one?.host ?? '' }]));
  const drop = (one: NameServer) => { const it = client.do('call', { ref: node.ref, action: 'remove_server', on: one.id, input: {} }); say(`${one.host} removed`, it.undo); };
  const look = async () => {
    setLooking(true);
    try {
      const { reply } = await client.do('call', { ref: node.ref, action: 'look', input: {} }, { quiet: true }).done;
      say(SAYS[(reply as { state: keyof typeof SAYS }).state]);
    } catch (e) {
      say(whyNot(e));
    } finally {
      setLooking(false);
    }
  };

  if (from) {
    return (
      <Section title="Fetched from another server">
        <Text><Strong>{from}</Strong>{` has the records of ${name}, and this server answers with them as well.`}</Text>
        {typeof domain?.fields.fetched === 'number' && <Text quiet>Last fetched <Ago at={domain.fields.fetched} /></Text>}
        <ActRow>
          <Act do={{ label: 'Fetch it now', icon: RotateCw, not: needsWrite, does: () => { client.do('call', { ref: node.ref, action: 'fetch_now', input: {} }); say('Looking for changes'); } }} />
          <Act do={{ label: 'Look after it here', not: needsAdmin, does: () => { const it = client.do('call', { ref: node.ref, action: 'unfollow', input: {} }); say('It is looked after here from now on', it.undo); } }} />
        </ActRow>
      </Section>
    );
  }
  return (
    <>
      <Section title="1. Where this server is">
        <Text quiet>The world asks name servers about a domain. These are yours, and both may be this computer.</Text>
        <List
          label="Name servers" onOpen={(one) => { if (can) change(one.server); }}
          rows={servers.map((one) => ({ id: one.id, name: one.host, server: one, note: hintOf(one.id) ?? (addressesOf(one).join(', ') || 'Found by its own domain') }))}
          acts={[{ id: 'server.change', label: 'Change', icon: Pencil, not: needsWrite, does: (one) => change(one.server) }, { id: 'server.remove', label: 'Remove', icon: Trash2, not: needsWrite, does: (one) => drop(one.server) }]}
        />
        <ActRow>
          {without.length > 0 && <Act main do={{ label: 'Set the address', not: needsWrite, does: where }} />}
          <Act do={{ label: 'Add a name server', icon: Plus, not: needsWrite, does: () => change() }} />
        </ActRow>
      </Section>
      <Section title="2. Let it answer">
        {at !== null && !onlyHere(at) ? <Text>It answers at <Code>{at}</Code>. Port 53 has to be open for UDP and TCP on the way there.</Text> : (
          <>
            <Text>{at === null ? 'This server does not answer questions about names yet. Whoever runs it starts it with this:' : `It only answers this computer, at ${at}. For the world, whoever runs it starts it with this:`}</Text>
            <Copy text="nbk serve --dns 0.0.0.0:53" />
          </>
        )}
      </Section>
      <Section title="3. Enter this at the registrar">
        <Text quiet>Where you bought the domain there is a page for name servers. Enter these names. For a name in the domain itself it also wants the address, and often calls that glue.</Text>
        <List label="For the registrar" rows={servers.map((one) => ({ id: one.id, name: one.host, note: isInside(one.host, name) ? addressesOf(one).join(', ') || 'Its address is missing, see above' : 'No address needed' }))} />
        <ActRow><Act do={{ label: 'Copy all of it', does: () => { void navigator.clipboard.writeText(servers.map((one) => [one.host, ...(isInside(one.host, name) ? addressesOf(one) : [])].join(' ')).join('\n')).then(() => say('Copied'), () => say('The browser does not allow copying')); } }} /></ActRow>
      </Section>
      <Section title="4. See whether it worked">
        {seen ? (
          <>
            <Text><Status live={{ tone: seen.state === 'ours' ? 'quiet' : 'trouble', text: SAYS[seen.state] }} /> <Ago at={seen.at} /></Text>
            {seen.state !== 'ours' && <List label="At the registrar" rows={seen.servers.map((one) => ({ id: one.host, name: one.host, note: one.addresses.length > 0 ? `${SAYS_SERVER[one.state]}: ${one.addresses.join(', ')}` : SAYS_SERVER[one.state] }))} />}
          </>
        ) : <Text quiet>This asks the name servers of the ending, such as .org, whom they send people to. After a change at the registrar it takes minutes, and sometimes a day.</Text>}
        <ActRow><Act do={{ label: looking ? 'Looking' : 'Check now', icon: RotateCw, not: () => (looking ? 'Looking' : needsWrite()), does: () => { void look(); } }} /></ActRow>
      </Section>
      <Section title="A server at home">
        <Text quiet>Name servers need an address that stays the same and that everybody can reach. A server at home often has neither. Then a small rented one answers in its place: another node.black, or any name server. It fetches the domain from here, so it has to reach this one, through an open port or a private network between the two.</Text>
        {readers.length > 0 && (
          <List
            label="Servers that fetch it" rows={readers.map((one) => ({ id: one.id, name: text(one, 'address'), note: text(one, 'problem') || (typeof one.fields.told === 'number' ? <>Told of the last change <Ago at={one.fields.told} /></> : 'Not told of anything yet') }))}
            acts={[{ id: 'reader.remove', label: 'Remove', icon: Trash2, not: needsAdmin, does: (one) => { const it = client.do('call', { ref: node.ref, action: 'drop_reader', on: one.id, input: {} }); say(`${one.name} is not told any more`, it.undo); } }]}
          />
        )}
        <ActRow><Act do={{ label: readers.length > 0 ? 'Add another server' : 'Use a second server', icon: Plus, not: needsAdmin, does: () => show((close) => <Second node={node} name={name} domain={domain} at={servers.flatMap(addressesOf)[0]} onClose={close} />) }} /></ActRow>
      </Section>
    </>
  );
}

/** Lets another server fetch the domain, and shows what to enter over there. The
 * key is only shown now. */
function Second({ node, name, domain, at, onClose }: { node: Entry; name: string; domain: NodeRecord | undefined; at: string | undefined; onClose: () => void }) {
  const client = useClient();
  const [made, setMade] = useState<{ key: string; secret: string } | null>(null);
  const known = text(domain, 'key_name');
  const fields: Field[] = [
    { id: 'address', name: 'Address of the other server', holds: 'text', required: true, example: '192.0.2.1' },
    ...(known ? [{ id: 'new', name: 'Make a new key', holds: 'bool' as const, help: 'The one from before stops working.' }] : []),
  ];
  if (made) {
    const from = at ? (at.includes(':') ? `[${at}]:53` : `${at}:53`) : 'ADDRESS-OF-THIS-SERVER:53';
    return (
      <Dialog title="On the other server" wide onClose={onClose}>
        <Text>In another node.black, add a domain and choose <Strong>Fetched from another server</Strong>. It asks for these. The key is not shown again.</Text>
        <Text quiet small>Name of the key</Text>
        <Copy text={made.key} />
        <Text quiet small>Key</Text>
        <Copy text={made.secret} />
        {forOthers({ domain: name, from, key: made.key, secret: made.secret }).map((one) => <Section key={one.name} title={`Or in ${one.name}`} quiet><Copy text={one.text} /></Section>)}
        <ActRow><Act main do={{ label: 'Done', does: onClose }} /></ActRow>
      </Dialog>
    );
  }
  return (
    <Dialog title="Use a second server" onClose={onClose}>
      <Form
        fields={fields} does="Go on" onCancel={onClose}
        onSave={async (values) => {
          const fresh = !known || values.new === true ? { key: known || `${name.replace(/[^a-z0-9]+/g, '-')}-second`, secret: newKey() } : null;
          try {
            const it = client.do('call', { ref: node.ref, action: 'share_zone', input: { address: values.address, ...(fresh && { key_name: fresh.key, key: fresh.secret }) } }, { quiet: true });
            await it.done;
          } catch (e) {
            return wrongIn(e, fields);
          }
          if (fresh) setMade(fresh);
          else { onClose(); say('It may fetch the domain with the same key'); }
          return undefined;
        }}
      >
        <Text quiet>It may fetch all records of this domain, and is told when one changes.</Text>
      </Form>
    </Dialog>
  );
}
