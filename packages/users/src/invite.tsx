// Making an avatar, and then letting somebody in to it: a person, with a link that
// works once, or an AI, over MCP.

import { go, toRef, useLinks, useMe } from '@node-black/app';
import { type Invitation, type User, useClient, useDo, useNode } from '@node-black/client';
import { Act, ActRow, Copy, Dialog, Form, Section, Text, useWords } from '@node-black/ui';
import { Link2 } from 'lucide-react';
import { useState } from 'react';
import { MCP } from './account.ts';

const handleOf = (name: string) => name.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '');

/** Whether they may let a person in to an avatar that nobody signs in to yet. If
 * not, why. */
export function useMayInvite(): string | undefined {
  const me = useMe();
  const { data: folder } = useNode(me ? me.users : null);
  return folder?.level === 'admin' || me?.level === 'admin' ? undefined : 'Needs somebody who manages avatars';
}

/** What to send somebody, so that they can come in. */
export function TheLink({ made: { code, until }, name }: { made: Pick<Invitation, 'code' | 'until'>; name: string }) {
  const links = useLinks();
  const { day } = useWords();
  return (
    <>
      <Text>Send this link to whoever is {name}. It works once, until {day(until)}, and lets them choose how they sign in.</Text>
      <Copy text={links.to(`/invite/${code}`)} />
      <Text quiet>Whoever has the link comes in as {name}, so send it in a way that only they can read.</Text>
    </>
  );
}

/** A link for an avatar that is there already. */
export function LetPersonIn({ user, onClose }: { user: User; onClose: () => void }) {
  const client = useClient();
  const [made, setMade] = useState<Invitation | null>(null);
  return (
    <Dialog title={`Let a person in to ${user.name}`} lead={{ icon: Link2 }} stays onClose={onClose} {...(made && { foot: <Act main do={{ label: 'Done', does: onClose }} /> })}>
      {made ? <TheLink made={made} name={user.name} /> : (
        <>
          <Text>{user.person ? `This is for somebody who lost every way to sign in to ${user.name}.` : `From then on ${user.name} is theirs alone. You cannot open its folder any more, and what you connected to it is cut off.`}</Text>
          <ActRow>
            <Act do={{ label: 'Cancel', does: onClose }} />
            <Act main do={{ label: 'Make a link', does: () => { client.do('invite', { user: user.id }).done.then(setMade, () => {}); } }} />
          </ActRow>
        </>
      )}
    </Dialog>
  );
}

export function Invite({ onClose, onMade }: { onClose: () => void; onMade?: (user: User) => void }) {
  const act = useDo();
  const client = useClient();
  const links = useLinks();
  const not = useMayInvite();
  const [name, setName] = useState('');
  const [made, setMade] = useState<User | null>(null);
  const [link, setLink] = useState<Invitation | null>(null);
  if (made) {
    return (
      <Dialog title={`${made.name} is there`} stays onClose={onClose} foot={<Act main do={{ label: 'Done', does: () => { onClose(); go(toRef(`node:${made.id}`)); } }} />}>
        {link ? <TheLink made={link} name={made.name} /> : (
          <>
            <Text>{made.name} starts with nothing but a folder of its own. Share more with it the way you would with anybody. Now somebody has to come in.</Text>
            <Section title="A person">
              <Text quiet>They get a link that works once, and {made.name} is theirs alone from then on.</Text>
              <ActRow><Act do={{ label: 'Make a link', icon: Link2, not: () => not, does: () => { client.do('invite', { user: made.id }).done.then(setLink, () => {}); } }} /></ActRow>
            </Section>
            <Section title="An AI">
              <Text quiet>Paste this address into an AI app, and pick {made.name} when it brings you back here.</Text>
              <Copy text={links.to(MCP)} />
            </Section>
          </>
        )}
      </Dialog>
    );
  }
  return (
    <Dialog title="Make an avatar" stays onClose={onClose}>
      <Text quiet>For a person, for an AI, or for both. Each avatar has its own folder and its own access.</Text>
      <Form
        fields={[
          { id: 'name', name: 'Name', holds: 'text', required: true, example: 'Dana Vogel' },
          { id: 'handle', name: 'Folder', holds: 'text', example: handleOf(name) || 'dana', help: 'In small letters. A person signs in with it as well. Left empty, it is made from the name.' },
        ]}
        start={{ name }} does="Make it" onCancel={onClose} onChange={(now) => setName(String(now.name ?? ''))}
        onSave={async (now) => {
          const called = String(now.name ?? '').trim();
          const handle = String(now.handle ?? '').trim() || handleOf(called);
          if (!handle) return { handle: 'Needs at least one letter or number' };
          const user = await act('add_avatar', { name: called, handle }, { quiet: true }).done;
          if (onMade) {
            onMade(user);
            return onClose();
          }
          return setMade(user);
        }}
      />
    </Dialog>
  );
}
