// Who comes, and asking more people.

import { useClient, useList } from '@node-black/client';
import { Act, ActRow, Dialog, Form, List, type Row, Section, show } from '@node-black/ui';
import { UserMinus, UserPlus } from 'lucide-react';
import { useMemo } from 'react';
import { invite, uninvite } from './change.ts';
import type { Placed, Reply } from './events.ts';
import type { Guest } from './types.ts';

const SAID: Record<Reply, string> = { yes: 'Yes', maybe: 'Maybe', no: 'No' };
interface Line extends Row {
  /** The way an action names them. */
  who: string;
}

export function Guests({ one, guests, asks }: { one: Placed; guests: readonly Guest[]; /** Whether whoever looks may change who comes. */ asks: boolean }) {
  const client = useClient();
  const { items: users } = useList('avatars', {});
  const lines = useMemo(() => guests.map((guest): Line => {
    const who = guest.user ?? guest.email ?? guest.name ?? '';
    const name = users.find((user) => user.id === guest.user)?.name ?? guest.name ?? guest.email ?? who;
    return {
      id: who, who, name, aside: guest.user === client.me ? 'You' : undefined, face: guest.user ?? { name, address: guest.email ?? '' },
      note: [guest.answer ? SAID[guest.answer] : 'Not answered', guest.optional && 'does not have to come', guest.note].filter(Boolean).join(', '),
    };
  }), [guests, users, client.me]);
  const people = useMemo(() => users.filter((user) => user.id !== client.me && !guests.some((guest) => guest.user === user.id)).map((user) => user.id), [users, guests, client.me]);
  if (lines.length === 0 && !asks) return null;
  return (
    <Section title="Guests" quiet>
      {lines.length > 0 && <List label="Guests" rows={lines} acts={asks ? [{ id: 'guest.off', label: 'Take off the list', icon: UserMinus, does: (line) => uninvite(client, one, line.who) }] : []} />}
      {asks && <ActRow><Act do={{ label: 'Invite', icon: UserPlus, does: () => show((close) => <Invite one={one} people={people} onClose={close} />) }} /></ActRow>}
    </Section>
  );
}

function Invite({ one, people, onClose }: { one: Placed; people: readonly string[]; onClose: () => void }) {
  const client = useClient();
  return (
    <Dialog title={`Invite to ${one.title}`} onClose={onClose}>
      <Form
        does="Invite" onCancel={onClose}
        fields={[
          { id: 'people', name: 'People', holds: { many: 'user' }, people },
          { id: 'guests', name: 'Others, by mail', holds: { many: 'address' } },
          { id: 'optional', name: 'They do not have to come', holds: 'bool' },
        ]}
        onSave={async (values) => {
          const all = [values.people, values.guests].flatMap((some) => (Array.isArray(some) ? some.map(String) : []));
          if (all.length === 0) return { people: 'Choose somebody' };
          try {
            await invite(client, one, all, values.optional === true);
          } catch (e) {
            return { people: e instanceof Error ? e.message : String(e) };
          }
          onClose();
          return undefined;
        }}
      />
    </Dialog>
  );
}
