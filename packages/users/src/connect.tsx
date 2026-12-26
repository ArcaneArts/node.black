// Connecting an AI over MCP, or a key for a script, and later changing what a key
// can reach.

import { AddSshKey, useLinks } from '@node-black/app';
import { type Connection, type Level, nodeOf, type Ref, refOf, useClient, useDo } from '@node-black/client';
import { Act, ActRow, Copy, Dialog, Form, listed, say, Section, show, Strip, Text, type Values } from '@node-black/ui';
import { KeyRound, Plug, Terminal, UserRoundPlus } from 'lucide-react';
import { useState } from 'react';
import { MCP } from './account.ts';
import { Invite } from './invite.tsx';
import { type Lit, Reach } from './map.tsx';
import { covers, type Spot, throughLimits, without, withIt } from './reach.ts';

export interface Account {
  user: { id: string; name: string };
  /** Whether it is whoever is looking. */
  self: boolean;
  map: Spot;
  /** What the avatar itself may do in a folder. */
  own: (id: string) => Level | null;
  /** What a set of folders is called. */
  said: (only: readonly string[] | null) => string;
  /** What is in their own folder, to think of before it is given away. */
  holds: readonly string[];
  /** What is connected over MCP now. */
  mcp: Connection | undefined;
}

interface Choice {
  name: string;
  /** What it may do and where. */
  limits: { level: Level; only: Ref[] | null };
  /** The same in words: `open projects and photos`. */
  can: string;
}

/** What a key is called and what it may use: when it is made, and later. */
function Choose({ account: { user, map, own, said, holds }, start, does, onCancel, onSave }: {
  account: Account;
  start: { name: string; level: Level; only: readonly string[] };
  does: string;
  onCancel: () => void;
  onSave: (choice: Choice) => Promise<void>;
}) {
  const [only, setOnly] = useState(start.only);
  const [values, setValues] = useState<Values>({ name: start.name, level: start.level === 'read' ? 'read' : 'write' });
  const level: Level = values.level === 'write' ? 'write' : 'read';
  const all = only.includes(map.id) ? null : only;
  const can = `${level === 'read' ? 'open' : 'open and change'} ${said(all)}`;
  const reachesOwn = only.length > 0 && covers(only, map, user.id);
  return (
    <Form
      fields={[
        { id: 'name', name: 'Name', holds: 'text', required: true, example: 'backup script', help: `History will say "${user.name}, through ${String(values.name || '…').slice(0, 60)}"` },
        { id: 'level', name: 'What may it do?', holds: { one_of: ['read', 'write'] }, options: { read: { name: 'Only open things' }, write: { name: 'Also change them' } }, help: 'Either way it can never decide who has access.' },
      ]}
      start={values} does={does} onCancel={onCancel} onChange={setValues}
      onSave={(now) => {
        if (only.length === 0) return { level: 'Choose at least one folder below' };
        return onSave({ name: String(now.name ?? '').trim(), limits: { level, only: all?.map((id) => refOf(id)) ?? null }, can });
      }}
    >
      <Section title="Which folders may it use?">
        <Text quiet small>Press a folder to add it, with everything in it. Press again to leave it out.</Text>
        <Reach map={map} label="Folders it may use" picks look={(id): Lit => ({ level: throughLimits(own(id), { level, only: [...only] }, map, id) })} onPress={({ id, closed }) => { if (!closed) setOnly((now) => (covers(now, map, id) ? without(now, map, id) : withIt(now, map, id))); }} />
      </Section>
      <Text quiet>{only.length > 0 ? `It can ${can}.` : 'Nothing chosen yet.'}</Text>
      {reachesOwn && holds.length > 0 && <Strip tone="attention">{`${user.name}'s`} own folder holds {listed(holds, { most: 4 })}.</Strip>}
    </Form>
  );
}

function YourKey({ made: { key, name, can }, address, onClose }: { made: { key: string; name: string; can: string }; address?: string; onClose: () => void }) {
  return (
    <Dialog title="Your key" lead={{ icon: KeyRound }} stays onClose={onClose} foot={<Act main do={{ label: 'Done', does: onClose }} />}>
      <Text>This is the only time it is shown. Put it where {name} can read it.</Text>
      <Copy text={key} />
      {address && <Section title="It connects to" quiet><Copy text={address} /></Section>}
      <Text quiet>It can {can}. If you lose it, cut it off and make another.</Text>
    </Dialog>
  );
}

/** What an AI can do that comes in here, and what happens to the one before. */
export function Before({ user, self, mcp }: Pick<Account, 'user' | 'self' | 'mcp'>) {
  return (
    <>
      <Text quiet>{self ? 'It can do everything you can, and history shows what it does as yours.' : `It can use ${user.name}'s own folder, and everything that is shared with ${user.name}.`}</Text>
      {mcp && <Strip tone="attention" title={`${mcp.name} is connected now.`}>An avatar has one AI at a time, so it stops when another one comes in.</Strip>}
    </>
  );
}

export function Connect({ account: it, changing, onClose, onDone }: { account: Account; changing?: Connection | undefined; onClose: () => void; onDone: (one: Connection) => void }) {
  const { user, self, map } = it;
  const client = useClient();
  const act = useDo();
  const links = useLinks();
  const [step, setStep] = useState<'address' | 'ai' | 'key' | { key: string; name: string; can: string; ai: boolean }>(changing ? 'key' : 'address');
  const back = { onBack: () => setStep('address') };

  if (typeof step === 'object') return <YourKey made={step} {...(step.ai && { address: links.to(MCP) })} onClose={onClose} />;
  if (step === 'address') {
    return (
      <Dialog title={self ? 'Connect an AI' : `Connect an AI to ${user.name}`} lead={{ icon: Plug }} onClose={onClose}>
        <Text>Paste this address into an AI app. It brings you back here, and you pick {self ? 'the avatar that it becomes' : user.name}.</Text>
        <Copy text={links.to(MCP)} />
        <Before {...it} />
        {self && (
          <Section title="For an AI that should have less than you" quiet>
            <Text quiet>Make an avatar for it. It starts with nothing, and you share folders with it.</Text>
            <ActRow><Act do={{ label: 'Make an avatar', icon: UserRoundPlus, does: () => { onClose(); show((close) => <Invite onClose={close} />); } }} /></ActRow>
          </Section>
        )}
        <Section title="For something that cannot open a browser" quiet>
          <ActRow>
            <Act do={{ label: 'A key for an AI', icon: KeyRound, does: () => setStep('ai') }} />
            <Act do={{ label: 'A key for a script', icon: Terminal, does: () => setStep('key') }} />
            <Act do={{ label: 'Add an SSH key', icon: KeyRound, does: () => { onClose(); show((close) => <AddSshKey user={user.id} onClose={close} />); } }} />
          </ActRow>
        </Section>
      </Dialog>
    );
  }
  if (step === 'ai') {
    return (
      <Dialog title="A key for an AI" lead={{ icon: KeyRound }} stays onClose={onClose} {...back}>
        <Form
          fields={[{ id: 'name', name: 'Name', holds: 'text', required: true, example: 'Claude on my laptop', help: 'To recognize it by on this page.' }]} does="Make the key" onCancel={onClose}
          onSave={async (now) => {
            const name = String(now.name ?? '').trim();
            const { connection, key } = await client.do('connect', { user: user.id, name, kind: 'mcp' }).done;
            onDone(connection);
            setStep({ key, name, can: self ? 'do everything you can' : `do what ${user.name} can`, ai: true });
          }}
        >
          <Before {...it} />
        </Form>
      </Dialog>
    );
  }
  return (
    <Dialog title={changing ? 'What it can reach' : 'A key for a script'} lead={{ icon: KeyRound }} wide stays onClose={onClose} {...(!changing && back)}>
      <Choose
        account={it} does={changing ? 'Save' : 'Make the key'} onCancel={onClose}
        start={{ name: changing?.name ?? '', level: changing && changing.limits.level !== 'read' ? 'write' : 'read', only: changing ? (changing.limits.only?.map(nodeOf) ?? [map.id]) : [] }}
        onSave={async ({ name, limits, can }) => {
          if (changing) {
            // Left out it would stay as it is, so everything has to be said.
            const done = act('set_connection', { id: changing.id, name, level: limits.level, only: limits.only ?? ['/'] });
            onDone(await done.done);
            say(`${name} can ${can}`, done.undo);
            return onClose();
          }
          const { connection, key } = await client.do('connect', { user: user.id, name, kind: 'key', ...limits }).done;
          onDone(connection);
          setStep({ key, name, can, ai: false });
        }}
      />
    </Dialog>
  );
}
