// Making an account, for a person or for an AI. A person gets a link that works
// once.

import { go, toRef, useLinks } from '@node-black/app';
import { useDo } from '@node-black/client';
import { Act, Copy, Dialog, Form, OneOf, say, Text, useWords } from '@node-black/ui';
import { useState } from 'react';
import { addressOf } from './connect.tsx';

const handleOf = (name: string) => name.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '');

export function Invite({ onClose }: { onClose: () => void }) {
  const act = useDo();
  const links = useLinks();
  const { day } = useWords();
  const [is, setIs] = useState<'person' | 'avatar'>('person');
  const [name, setName] = useState('');
  const [made, setMade] = useState<{ id: string; name: string; handle: string; code?: string; until?: number } | null>(null);
  if (made) {
    return (
      <Dialog title={`${made.name} has an account`} stays onClose={onClose} foot={<Act main do={{ label: 'Done', does: () => { onClose(); go(toRef(`node:${made.id}`)); } }} />}>
        {made.code ? (
          <>
            <Text>Send this link to {made.name}. It works once, until {day(made.until ?? 0)}, and lets them choose how they sign in.</Text>
            <Copy text={links.to(`/invite/${made.code}`)} />
            <Text quiet>Whoever has the link can open the account, so send it in a way that only {made.name} can read.</Text>
          </>
        ) : (
          <>
            <Text>Paste this address into an AI app. Whatever connects there becomes {made.name}.</Text>
            <Copy text={links.to(addressOf(made.handle, true))} />
            <Text quiet>It starts with nothing but its own folder. Share a folder with it the way you would with a person.</Text>
          </>
        )}
      </Dialog>
    );
  }
  return (
    <Dialog title="Make an account" stays onClose={onClose}>
      <OneOf label="Who it is for" options={[{ id: 'person', name: 'A person' }, { id: 'avatar', name: 'An AI' }]} value={is} onPick={setIs} />
      <Form
        key={is}
        fields={[
          { id: 'name', name: 'Name', holds: 'text', required: true, example: is === 'person' ? 'Dana Vogel' : 'Claude', help: is === 'avatar' ? 'Several AI apps can connect to it, and all act under this name.' : undefined },
          { id: 'handle', name: is === 'person' ? 'Signs in as' : 'Folder', holds: 'text', example: handleOf(name) || 'dana', help: 'The name of their folder, in small letters. Left empty, it is made from the name.' },
        ]}
        start={{ name }} does={is === 'person' ? 'Make a link' : 'Make the account'} onCancel={onClose} onChange={(now) => setName(String(now.name ?? ''))}
        onSave={async (now) => {
          const called = String(now.name ?? '').trim();
          const handle = String(now.handle ?? '').trim() || handleOf(called);
          if (!handle) return { handle: 'Needs at least one letter or number' };
          const user = await act('add_avatar', { name: called, handle, avatar: is === 'avatar' }, { quiet: true }).done;
          if (is === 'avatar') return setMade({ id: user.id, name: called, handle });
          const { code, until } = await act('invite', { user: user.id }, { quiet: true }).done;
          setMade({ id: user.id, name: called, handle, code, until });
          say(`${called} is in the list of people`);
        }}
      />
    </Dialog>
  );
}
