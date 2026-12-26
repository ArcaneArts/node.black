// Mail for the domain: its addresses, what others need to find it and believe it,
// and how it goes out.

import { type Entry, type NodeRecord, refOf, useAsk, useClient, useList, useRecords } from '@node-black/client';
import { Act, ActRow, Copy, Dialog, type Field, Form, List, Loading, Nothing, say, Section, show, Status, Text, type Values } from '@node-black/ui';
import { AtSign, CornerDownRight, Pencil, Plus, RotateCw, Trash2 } from 'lucide-react';
import { useMemo, useState } from 'react';
import { wrongIn } from './make.tsx';
import { isRest, type MailReply, type Need, NEEDS, onlyHere, restOf, SAYS_NEED, type MailSeen, SEES, text } from './model.ts';
import { whyNot } from './screen.tsx';

const NEW = 'new';
const RELAY: Field[] = [
  { id: 'host', name: 'Name of this mail server', holds: 'text', required: true, help: 'Others send mail to this name, so it has to lead here.' },
  { id: 'relay', name: 'How mail goes out', holds: { one_of: ['straight', 'through'] }, required: true, options: {
    straight: { name: 'Straight to whoever it is for', note: 'Needs a public address and an open port 25' },
    through: { name: 'Through another mail server', note: 'A service for that, or a small rented server' },
  } },
  ...([
    { id: 'relay_host', name: 'That server', holds: 'text', required: true, example: 'smtp.example.org' },
    { id: 'relay_port', name: 'Port', holds: 'number', example: '587' },
    { id: 'relay_tls', name: 'Protection', holds: { one_of: ['later', 'always', 'never'] }, options: { always: { name: 'TLS' }, later: { name: 'STARTTLS' }, never: { name: 'None', note: 'Only inside your own network' } } },
    { id: 'relay_user', name: 'Signs in as', holds: 'text' },
    { id: 'relay_password', name: 'Password', holds: 'secret' },
    { id: 'relay_spf', name: 'What it wants in the SPF record', holds: 'text', example: 'include:spf.example.org', help: 'Its instructions say it. Without it, others may not believe your mail.' },
  ] satisfies Field[]).map((one): Field => ({ ...one, when: (values) => values.relay === 'through' })),
  { id: 'daily', name: 'People one inbox may write to in a day', holds: 'number', example: '500', help: 'So that somebody who gets into an inbox cannot send junk to the whole world.' },
];

export function MailSide({ node, name, domain, changed }: { node: Entry; name: string; domain: NodeRecord | undefined; changed: string }) {
  const client = useClient();
  const { records } = useRecords(node.ref, { kind: 'address', limit: 1000 });
  // Asked again when something in it changed, because that changes the answer.
  const again = `${changed}-${records.length}`;
  const { data, loading } = useAsk('call', useMemo(() => ({ ref: node.ref, action: 'mail', input: {} }), [node.ref, again]));
  const mail = data?.reply as MailReply | undefined;
  const inboxes = useInboxes();
  const [sees, setSees] = useState<readonly MailSeen[] | null>(null);
  const [looking, setLooking] = useState(false);
  const not = () => (text(domain, 'from') ? 'Look after the domain here first' : node.level === 'read' ? 'Needs Write' : undefined);
  const notAdmin = () => (node.level === 'admin' ? undefined : 'Needs Admin');
  const call = (action: string, input: Record<string, unknown>, on?: string) => client.do('call', { ref: node.ref, action, input, ...(on && { on }) }, { quiet: true });
  const ask = (title: string, fields: Field[], start: Values, does: string, save: (values: Values) => Promise<void>, about?: string) => show((close) => (
    <Dialog title={title} stays={fields.length > 1} onClose={close}>
      <Form fields={fields} start={start} does={does} onCancel={close} onSave={async (values) => { try { await save(values); close(); return undefined; } catch (e) { return wrongIn(e, fields); } }}>
        {about && <Text quiet>{about}</Text>}
      </Form>
    </Dialog>
  ));

  const where = (start: string): [Field, Values] => [
    { id: 'to', name: 'Leads to', holds: { one_of: [NEW, ...inboxes.all.map((one) => one.ref)] }, required: true, options: { [NEW]: { name: 'A new inbox', note: 'In your own folder, until you share it' }, ...Object.fromEntries(inboxes.all.map((one) => [one.ref, { name: one.name }])) } },
    { to: start },
  ];
  const lead = async (to: unknown, called: string): Promise<string> => (to === NEW ? (await client.do('create', { in: refOf(client.me), name: called, kind: inboxes.kind, rename: true }, { quiet: true }).done).entry.ref : String(to));
  const add = (rest: boolean) => {
    const [field, start] = where(NEW);
    const front: Field[] = rest ? [] : [{ id: 'name', name: 'Address', holds: 'text', required: true, example: 'hello', help: `What stands in front of @${name}.` }];
    ask(rest ? 'Everything else' : 'New address', [...front, field], start, rest ? 'Lead it there' : 'Add the address', async (values) => {
      const typed = rest ? '*' : String(values.name).trim();
      const to = await lead(values.to, rest ? name : `${typed.split('@')[0]}@${name}`);
      const it = call('add_address', { name: typed, to });
      try { await it.done; } catch (e) {
        if (values.to === NEW) client.do('trash', { ref: to }, { quiet: true }).done.catch(() => {});
        throw e;
      }
      say(rest ? `Whatever nobody else has at ${name} goes there` : `${typed.split('@')[0]}@${name} is here`, it.undo);
    }, rest ? `Mail to an address at ${name} that does not exist is refused. With this it goes to one inbox. Expect more junk there.` : undefined);
  };
  const move = (one: NodeRecord) => {
    const [field, start] = where(text(one, 'to'));
    ask(shownAddress(one), [field], start, 'Save', async (values) => { const it = call('change_address', { to: await lead(values.to, text(one, 'address')) }, one.id); await it.done; say('Saved', it.undo); });
  };
  const drop = (one: NodeRecord) => { const it = call('remove_address', {}, one.id); it.done.then(() => say(`${shownAddress(one)} is gone. Mail to it is refused.`, it.undo), (e) => say(whyNot(e))); };

  const fill = async (replace: boolean, ips: Values = {}, only?: string) => {
    const it = call('mail_records', { ...(replace && { replace }), ...(only && { only: [only] }), ...(ips.ipv4 ? { ipv4: ips.ipv4 } : {}), ...(ips.ipv6 ? { ipv6: ips.ipv6 } : {}) });
    const { reply } = await it.done;
    const { added } = reply as { added: number };
    say(added === 0 ? 'Nothing was missing' : added === 1 ? 'One record added' : `${added} records added`, it.undo);
  };
  const needs = mail?.needs ?? [];
  const missing = needs.filter((one) => one.state === 'missing' && !one.optional);
  const others = needs.filter((one) => one.state === 'other');
  const address = missing.find((one) => one.id === 'address' && one.value === '');
  const addAll = () => {
    if (!address) { fill(false).catch((e) => say(whyNot(e))); return; }
    ask('Where is this mail server?', [{ id: 'ipv4', name: 'IPv4 address', holds: 'text', example: '192.0.2.1' }, { id: 'ipv6', name: 'IPv6 address', holds: 'text', example: '2001:db8::1' }], {}, 'Add the records', (values) => fill(false, values), `The address the world reaches ${mail?.host ?? name} at. One is enough.`);
  };
  const replace = (one: Need) => ask(NEEDS[one.id].name, [], {}, one.id === 'spf' ? 'Change it' : 'Use this server', () => fill(true, {}, one.id), one.id === 'mx'
    ? `Mail goes to ${one.now.join(', ')} now. After this it comes here. The old records are switched off and not removed.`
    : `It says "${one.now.join(' ')}" now. After this it says "${one.value}". The old one is switched off and not removed.`);
  const look = async () => {
    setLooking(true);
    try { setSees(((await call('look_at_mail', {}).done).reply as { sees: MailSeen[] }).sees); } catch (e) { say(whyNot(e)); } finally { setLooking(false); }
  };
  const settings = () => {
    const known = mail?.sending ?? {};
    ask('How mail goes out', RELAY, { ...known, host: mail?.host ?? '', relay: known.relay_host ? 'through' : 'straight' }, 'Save', async ({ relay, ...values }) => {
      const through = relay === 'through';
      const input = Object.fromEntries(RELAY.filter(({ id }) => id !== 'relay' && !(id === 'relay_password' && !values[id])).map(({ id }) => [id, !through && id.startsWith('relay_') ? null : values[id] ?? null]));
      const it = call('mail_settings', input);
      await it.done;
      say('Saved', it.undo);
    }, mail?.relay_password ? 'The password is kept. Type it only for another server, or if it changed.' : undefined);
  };
  const off = () => { const it = call('mail_off', {}); it.done.then(() => say(`${name} has no mail here any more`, it.undo), (e) => say(whyNot(e))); };

  if (loading && !mail) return <Loading />;
  if (!mail) return null;
  if (!mail.on && records.length === 0) {
    return <Nothing title={`No mail at ${name} yet`} icon={AtSign} act={{ label: 'Add an address', icon: Plus, not, does: () => add(false) }}>{`An address such as hello@${name} leads to an inbox here, and mail to it comes straight to this server.`}</Nothing>;
  }
  const rest = records.find(isRest);
  const at = mail.listens_at;
  const host = mail.host ?? `mail.${name}`;
  return (
    <>
      <Section title="Addresses">
        <List
          label="Addresses" onOpen={(one) => { if (!not()) move(one.record); }}
          rows={[...records].sort(restOf).map((one) => ({ id: one.id, name: shownAddress(one), note: `Leads to ${inboxes.nameOf(text(one, 'to'))}`, icon: isRest(one) ? CornerDownRight : AtSign, record: one }))}
          acts={[{ id: 'address.move', label: 'Lead it somewhere else', icon: Pencil, not, does: (one) => move(one.record) }, { id: 'address.remove', label: 'Remove', icon: Trash2, not, does: (one) => drop(one.record) }]}
        />
        <ActRow>
          <Act main={missing.length === 0} do={{ label: 'Add an address', icon: Plus, not, does: () => add(false) }} />
          {!rest && <Act do={{ label: 'Take everything else', not, does: () => add(true) }} />}
        </ActRow>
      </Section>
      <Section title="1. What others look for">
        <Text quiet>Before they send mail here, or believe that some is from you, others look at these records.</Text>
        <List
          label="Records for mail"
          rows={needs.filter((one) => !one.optional || one.state === 'there').map((one) => ({ id: one.id, name: NEEDS[one.id].name, note: <Status live={{ tone: one.state === 'there' ? 'quiet' : 'trouble', text: one.state === 'there' ? NEEDS[one.id].why : one.state === 'other' ? `${SAYS_NEED.other}: ${one.now.join(', ')}` : SAYS_NEED.missing }} />, need: one }))}
          acts={[{ id: 'need.replace', label: 'Change it', fits: (one) => one.need.state === 'other', not, does: (one) => replace(one.need) }]}
        />
        <ActRow>
          {missing.length > 0 && <Act main do={{ label: missing.length === 1 ? 'Add the missing record' : `Add the ${missing.length} missing records`, icon: Plus, not, does: addAll }} />}
          {others.map((one) => <Act key={one.id} do={{ label: one.id === 'mx' ? 'Take the mail here' : `Change ${NEEDS[one.id].short}`, not, does: () => replace(one) }} />)}
        </ActRow>
      </Section>
      <Section title="2. Let it take mail">
        {at !== null && !onlyHere(at) ? <Text>{`It takes mail at ${at}. Port 25 has to be open on the way there.`}</Text> : (
          <>
            <Text>{at === null ? 'This server does not take mail yet. Whoever runs it starts it with this:' : `It only takes mail from this computer, at ${at}. For the world, whoever runs it starts it with this:`}</Text>
            <Copy text={`nbk serve --mail 0.0.0.0:25 --mail-name ${host}`} />
          </>
        )}
        {at !== null && mail.calls_itself !== null && mail.calls_itself !== host && <Text quiet>{`This server calls itself ${mail.calls_itself}, and the domain says ${host}. Both should be the same.`}</Text>}
      </Section>
      <Section title="3. See whether it works">
        <Text quiet>This asks the name servers of the world what they say about it. Whether port 25 is open shows with the first mail from outside, so write one to yourself from somewhere else.</Text>
        {sees && <List label="What the world sees" rows={sees.map((one) => ({ id: one.id, name: SEES[one.id].name, note: <Status live={{ tone: one.state === 'fine' ? 'quiet' : 'trouble', text: one.state === 'fine' ? 'Fine' : one.state === 'missing' ? SEES[one.id].missing : `Says ${one.sees.join(', ')}` }} /> }))} />}
        <ActRow><Act do={{ label: looking ? 'Looking' : 'Check now', icon: RotateCw, not: () => (looking ? 'Looking' : node.level === 'read' ? 'Needs Write' : undefined), does: () => { void look(); } }} /></ActRow>
      </Section>
      <Section title="How it goes out">
        <Text>{typeof mail.sending.relay_host === 'string' ? `Through ${mail.sending.relay_host}, signed as ${name}.` : `Straight to the servers of whoever it is for, signed as ${name}.`}</Text>
        <Text quiet>From a server at home this often fails: many providers close port 25, and large mail services take little from an address at home. Then a service for sending, or a small rented server, can pass it on.</Text>
        <ActRow>
          <Act do={{ label: 'Change', icon: Pencil, not: notAdmin, does: settings }} />
          <Act do={{ label: 'Have no mail here any more', not: notAdmin, does: off }} />
        </ActRow>
      </Section>
    </>
  );
}

const shownAddress = (one: NodeRecord): string => (isRest(one) ? 'Everything else' : text(one, 'address'));

/** Everything that can take mail: nodes of a kind that something can arrive for. */
function useInboxes(): { kind: string; all: readonly Entry[]; nameOf: (ref: string) => string } {
  const { data: drivers } = useAsk('kinds', {});
  const kind = (drivers ?? []).flatMap((one) => one.kinds).find((one) => one.runners.some((runner) => runner.when === 'arrives'))?.id ?? '';
  const { items } = useList('find', kind ? { kind } : null);
  return { kind, all: items.filter((one) => one.level !== null), nameOf: (ref) => items.find((one) => one.ref === ref)?.name ?? 'an inbox you cannot open' };
}
