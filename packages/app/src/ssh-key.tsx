// Adding an SSH key to an account, for Git.

import { Problem, useClient } from '@node-black/client';
import { Copy, Dialog, Form, say, Text } from '@node-black/ui';
import { KeyRound } from 'lucide-react';

/** Takes the public half of a key. It goes on their own account, or on that of
 * `user`. */
export function AddSshKey({ user, onClose, onDone }: { user?: string; onClose: () => void; onDone?: () => void }) {
  const client = useClient();
  return (
    <Dialog title="Add an SSH key" lead={{ icon: KeyRound }} stays onClose={onClose}>
      <Text>A key has two halves. Paste the public one here, which is one line. This shows it, or makes a key first if you have none:</Text>
      <Copy text="cat ~/.ssh/id_ed25519.pub || (ssh-keygen -t ed25519 && cat ~/.ssh/id_ed25519.pub)" />
      <Form
        fields={[
          { id: 'public_key', name: 'Public key', holds: 'text', required: true, example: 'ssh-ed25519 AAAA… sam@laptop' },
          { id: 'name', name: 'Name', holds: 'text', help: 'Left out, it is what stands at the end of the key' },
          { id: 'level', name: 'What may it do?', holds: { one_of: ['write', 'read'] }, options: { write: { name: 'Fetch and push' }, read: { name: 'Only fetch' } } },
        ]}
        start={{ level: 'write' }} does="Add the key" onCancel={onClose}
        onSave={async ({ public_key, name, level }) => {
          try {
            const added = await client.do('add_ssh_key', { ...(user !== undefined && { user }), public_key: String(public_key ?? '').trim(), ...(name && { name: String(name) }), level: level === 'read' ? 'read' : 'write' }, { quiet: true }).done;
            say(`${added.name} can ${level === 'read' ? 'fetch' : 'fetch and push'} now`);
            onDone?.();
            onClose();
          } catch (e) {
            if (e instanceof Problem && e.wrong.error === 'bad_input' && e.wrong.field) return { [e.wrong.field]: `This ${e.wrong.why}` };
            throw e;
          }
        }}
      />
    </Dialog>
  );
}
