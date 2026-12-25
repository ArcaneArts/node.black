// Connecting an AI or a script, and later changing what one can reach.

import { useLinks } from '@node-black/app';
import type { Connection, Level } from '@node-black/client';
import { useClient, useDo } from '@node-black/client';
import { Act, ActRow, Copy, Dialog, Form, listed, say, Section, Strip, Text, type Values } from '@node-black/ui';
import { KeyRound, Terminal } from 'lucide-react';
import { useState } from 'react';
import { type Lit, Reach } from './map.tsx';
import { covers, type Spot, throughLimits, without, withIt } from './reach.ts';

/** Where an AI connects, for `useLinks().to`. */
export const addressOf = (handle: string, avatar: boolean): string => `/mcp${avatar ? `/${handle}` : ''}`;

export function Connect({ user, map, own, said, holds, changing, onClose, onDone }: {
  user: { id: string; name: string; handle: string; avatar: boolean };
  map: Spot;
  /** What the account itself may do in a folder. */
  own: (id: string) => Level | null;
  /** What a set of folders is called. */
  said: (only: readonly string[] | null) => string;
  /** What is in their own folder, to think of before it is given away. */
  holds: readonly string[];
  changing?: Connection | undefined;
  onClose: () => void;
  onDone: (one: Connection) => void;
}) {
  const client = useClient();
  const act = useDo();
  const links = useLinks();
  const [step, setStep] = useState<'address' | 'choose' | { key: string; name: string; can: string }>(changing ? 'choose' : 'address');
  const [only, setOnly] = useState<readonly string[]>(() => (changing ? (changing.limits.only ?? [map.id]) : []));
  const [values, setValues] = useState<Values>({ name: changing?.name ?? '', level: changing?.limits.level === 'write' ? 'write' : 'read' });
  const level: Level = values.level === 'write' ? 'write' : 'read';
  const all = only.includes(map.id) ? null : only;
  const can = user.avatar ? `use everything shared with ${user.name}` : `${level === 'read' ? 'open' : 'open and change'} ${said(all)}`;
  const reachesOwn = !user.avatar && only.length > 0 && covers(only, map, user.id);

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
          <ActRow><Act do={{ label: 'Make a key instead', icon: Terminal, does: () => setStep('choose') }} /></ActRow>
        </Section>
        {!user.avatar && <Section title="For an AI the whole team works with" quiet><Text quiet>Ask whoever manages users for an account of its own. It starts with nothing, and people share folders with it.</Text></Section>}
      </Dialog>
    );
  }
  return (
    <Dialog title={changing ? 'What it can reach' : 'A key for a script'} lead={{ icon: KeyRound }} wide stays onClose={onClose} {...(!changing && { onBack: () => setStep('address') })}>
      <Form
        fields={[
          { id: 'name', name: 'Name', holds: 'text', required: true, example: 'backup script', help: `History will say "${user.name}${user.avatar ? '' : `, through ${String(values.name || '…').slice(0, 60)}`}"` },
          ...(user.avatar ? [] : [{ id: 'level', name: 'What may it do?', holds: { one_of: ['read', 'write'] }, options: { read: { name: 'Only open things' }, write: { name: 'Also change them' } }, help: 'Either way it can never decide who has access.' } as const]),
        ]}
        start={values} does={changing ? 'Save' : 'Make the key'} onCancel={onClose} onChange={setValues}
        onSave={async (now) => {
          const name = String(now.name ?? '').trim();
          if (!user.avatar && only.length === 0) return { level: 'Choose at least one folder below' };
          const limits = user.avatar ? {} : { level, only: all?.map((id) => `node:${id}` as const) ?? null };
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
    </Dialog>
  );
}

