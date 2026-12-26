// Connecting an AI or a script, and later changing what one can reach.

import { AddSshKey, useLinks } from '@node-black/app';
import { type Connection, type Level, nodeOf, type Ref, refOf, useClient, useDo } from '@node-black/client';
import { Act, ActRow, Copy, Dialog, Form, listed, say, Section, show, Strip, Text, type Values } from '@node-black/ui';
import { KeyRound, Terminal } from 'lucide-react';
import { useState } from 'react';
import { type Lit, Reach } from './map.tsx';
import { covers, type Spot, throughLimits, without, withIt } from './reach.ts';

/** Where an AI connects, for `useLinks().to`. */
export const addressOf = (handle: string, avatar: boolean): string => `/mcp${avatar ? `/${handle}` : ''}`;

export interface Account {
  user: { id: string; name: string; handle: string; avatar: boolean };
  map: Spot;
  /** What the account itself may do in a folder. */
  own: (id: string) => Level | null;
  /** What a set of folders is called. */
  said: (only: readonly string[] | null) => string;
  /** What is in their own folder, to think of before it is given away. */
  holds: readonly string[];
}

export interface Choice {
  name: string;
  /** What it may do and where. An avatar has whatever is shared with it, so there
   * is nothing to choose. */
  limits: { level: Level; only: Ref[] | null } | null;
  /** The same in words: `open projects and photos`. */
  can: string;
}

/** What an AI or a script is called and what it may use: the same for a key, for
 * a program that asks to be let in, and for changing it later. */
export function Choose({ account: { user, map, own, said, holds }, start, example, does, no, onCancel, onSave }: {
  account: Account;
  start: { name: string; level: Level; only: readonly string[] };
  example?: string;
  does: string;
  /** What the way out is called, if it is an answer as well. */
  no?: string;
  onCancel: () => void;
  onSave: (choice: Choice) => Promise<Readonly<Record<string, string>> | void>;
}) {
  const [only, setOnly] = useState(start.only);
  const [values, setValues] = useState<Values>({ name: start.name, level: start.level === 'write' ? 'write' : 'read' });
  const level: Level = values.level === 'write' ? 'write' : 'read';
  const all = only.includes(map.id) ? null : only;
  const can = user.avatar ? `use everything shared with ${user.name}` : `${level === 'read' ? 'open' : 'open and change'} ${said(all)}`;
  const reachesOwn = !user.avatar && only.length > 0 && covers(only, map, user.id);
  return (
    <Form
      fields={[
        { id: 'name', name: 'Name', holds: 'text', required: true, ...(example && { example }), help: `History will say "${user.name}, through ${String(values.name || '…').slice(0, 60)}"` },
        ...(user.avatar ? [] : [{ id: 'level', name: 'What may it do?', holds: { one_of: ['read', 'write'] }, options: { read: { name: 'Only open things' }, write: { name: 'Also change them' } }, help: 'Either way it can never decide who has access.' } as const]),
      ]}
      start={values} does={does} {...(no && { no })} onCancel={onCancel} onChange={setValues}
      onSave={(now) => {
        if (!user.avatar && only.length === 0) return { level: 'Choose at least one folder below' };
        return onSave({ name: String(now.name ?? '').trim(), limits: user.avatar ? null : { level, only: all?.map((id) => refOf(id)) ?? null }, can });
      }}
    >
      {!user.avatar && (
        <Section title="Which folders may it use?">
          <Text quiet small>Press a folder to add it, with everything in it. Press again to leave it out.</Text>
          <Reach map={map} label="Folders it may use" picks look={(id): Lit => ({ level: throughLimits(own(id), { level, only: [...only] }, map, id) })} onPress={({ id, closed }) => { if (!closed) setOnly((now) => (covers(now, map, id) ? without(now, map, id) : withIt(now, map, id))); }} />
        </Section>
      )}
      <Text quiet>{user.avatar || only.length > 0 ? `It can ${can}.` : 'Nothing chosen yet.'}</Text>
      {reachesOwn && holds.length > 0 && <Strip tone="attention">Your own folder holds {listed(holds, { most: 4 })}.</Strip>}
    </Form>
  );
}

export function Connect({ account, changing, onClose, onDone }: { account: Account; changing?: Connection | undefined; onClose: () => void; onDone: (one: Connection) => void }) {
  const { user, map } = account;
  const client = useClient();
  const act = useDo();
  const links = useLinks();
  const [step, setStep] = useState<'address' | 'choose' | { key: string; name: string; can: string }>(changing ? 'choose' : 'address');

  if (typeof step === 'object') {
    return (
      <Dialog title="Your key" lead={{ icon: KeyRound }} stays onClose={onClose} foot={<Act main do={{ label: 'Done', does: onClose }} />}>
        <Text>This is the only time it is shown. Put it where {step.name} can read it.</Text>
        <Copy text={step.key} />
        <Text quiet>It can {step.can}. If you lose it, cut it off and make another.</Text>
      </Dialog>
    );
  }
  if (step === 'address') {
    return (
      <Dialog title="Connect an AI" onClose={onClose}>
        <Text>{user.avatar ? `Paste this address into an AI app. Whatever connects here becomes ${user.name} and can use everything shared with it.` : 'Paste this address into your AI app. It brings you back here, and you choose which folders it may use.'}</Text>
        <Copy text={links.to(addressOf(user.handle, user.avatar))} />
        <Section title="For something that cannot open a browser" quiet>
          <ActRow><Act do={{ label: 'Make a key instead', icon: Terminal, does: () => setStep('choose') }} /><Act do={{ label: 'Add an SSH key', icon: KeyRound, does: () => { onClose(); show((close) => <AddSshKey user={user.id} onClose={close} />); } }} /></ActRow>
        </Section>
        {!user.avatar && <Section title="For an AI the whole team works with" quiet><Text quiet>Ask whoever manages users for an account of its own. It starts with nothing, and people share folders with it.</Text></Section>}
      </Dialog>
    );
  }
  return (
    <Dialog title={changing ? 'What it can reach' : 'A key for a script'} lead={{ icon: KeyRound }} wide stays onClose={onClose} {...(!changing && { onBack: () => setStep('address') })}>
      <Choose
        account={account} example="backup script" does={changing ? 'Save' : 'Make the key'} onCancel={onClose}
        start={{ name: changing?.name ?? '', level: changing?.limits.level === 'write' ? 'write' : 'read', only: changing ? (changing.limits.only?.map(nodeOf) ?? [map.id]) : [] }}
        onSave={async ({ name, limits, can }) => {
          if (changing) {
            const it = act('set_connection', { id: changing.id, name, ...limits });
            onDone(await it.done);
            say(`${name} can ${can}`, it.undo);
            return onClose();
          }
          const { connection, key } = await client.do('connect', { user: user.id, name, kind: 'key', level: 'write', ...limits }).done;
          onDone(connection);
          setStep({ key, name, can });
        }}
      />
    </Dialog>
  );
}

