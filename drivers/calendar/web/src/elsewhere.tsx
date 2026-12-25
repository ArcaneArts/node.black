// The calendars here in another app, such as the one that is on a phone
// already. It gets a key of its own, for these calendars and nothing else.

import { useLinks, useMe } from '@node-black/app';
import { useClient } from '@node-black/client';
import { Act, Copy, Dialog, Form, Section, Strip, Text } from '@node-black/ui';
import { KeyRound, Smartphone } from 'lucide-react';
import { useState } from 'react';

export function Elsewhere({ calendars, onClose }: { calendars: readonly { ref: string; name: string }[]; onClose: () => void }) {
  const client = useClient();
  const me = useMe();
  const links = useLinks();
  const [made, setMade] = useState<{ name: string; key: string } | null>(null);
  const server = new URL(links.to('/')).origin;
  if (made && me) {
    return (
      <Dialog title="Fill this in" lead={{ icon: KeyRound }} stays onClose={onClose} foot={<Act main do={{ label: 'Done', does: onClose }} />}>
        <Text>Add an account to {made.name}. If it asks for the type, choose CalDAV.</Text>
        {server.startsWith('http:') && <Strip tone="attention">Apple's Calendar only signs in where the address begins with https. This one does not.</Strip>}
        <Section title="Server" quiet><Copy text={server} /></Section>
        <Section title="User name" quiet><Copy text={me.user.handle} /></Section>
        <Section title="Password" quiet><Copy text={made.key} /></Section>
        <Text quiet>This password is only for that app, and is shown once. If you lose the device, cut it off on the page of your account.</Text>
      </Dialog>
    );
  }
  const options = Object.fromEntries(calendars.map((it) => [it.ref, { name: it.name }]));
  return (
    <Dialog title="Use in another app" lead={{ icon: Smartphone }} onClose={onClose}>
      <Text>Apple Calendar, Thunderbird, and DAVx⁵ on Android can show your calendars and add to them.</Text>
      <Form
        does="Go on" onCancel={onClose} start={{ name: '', level: 'write', only: calendars.map((it) => it.ref) }}
        fields={[
          { id: 'name', name: 'Which app is it for?', holds: 'text', required: true, example: 'Calendar on my phone' },
          { id: 'only', name: 'What can it see?', holds: { many: { one_of: Object.keys(options) } }, options },
          { id: 'level', name: 'What may it do?', holds: { one_of: ['write', 'read'] }, options: { write: { name: 'Add and change' }, read: { name: 'Only look' } } },
        ]}
        onSave={async (values) => {
          const only = (Array.isArray(values.only) ? values.only : []).map(String);
          if (only.length === 0) return { only: 'Choose at least one' };
          const name = String(values.name).trim();
          const { key } = await client.do('connect', { name, kind: 'key', level: values.level === 'read' ? 'read' : 'write', only }).done;
          setMade({ name, key });
          return undefined;
        }}
      />
    </Dialog>
  );
}
