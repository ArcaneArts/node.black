// Connecting a folder on another server, and changing how it is connected.

import { chooseIn, go, toRef } from '@node-black/app';
import { type Client, type Entry, useAsk, useClient } from '@node-black/client';
import { Dialog, Form, Loading, say, show, Text, type Values } from '@node-black/ui';
import { useState } from 'react';
import { fieldsOf, givenOf, nameOf, startOf, wrongIn } from './given.ts';

/** Asks how to connect, and makes it in this folder. */
export const askConnect = (folder: Entry): void => { show((close) => <Connect folder={folder} onClose={close} />); };

/** Asks what should be different, such as a new password. */
export const askChange = (node: Entry): void => { show((close) => <Change node={node} onClose={close} />); };

function Connect({ folder, onClose }: { folder: Entry; onClose: () => void }) {
  const client = useClient();
  const fields = [...fieldsOf(), { id: 'name', name: 'What it is called here', holds: 'text', example: 'Photos' } as const];
  return (
    <Dialog title="Connect a folder on another server" stays onClose={onClose}>
      <Form
        fields={fields} start={startOf()} does="Connect" onCancel={onClose}
        onSave={async (values) => {
          const given = givenOf(values, fieldsOf());
          const name = String(values.name ?? '').trim() || nameOf(given);
          try {
            const it = client.do('create', { in: folder.ref, name, kind: 'elsewhere', rename: true, input: given }, { quiet: true });
            const { entry } = await it.done;
            chooseIn(folder.ref, entry.ref);
            onClose();
            go(toRef(entry.ref));
            say(`${entry.name} is connected`, it.undo);
            return undefined;
          } catch (e) {
            return wrongIn(e, fields, values);
          }
        }}
      >
        <Text quiet>Everybody who can open {folder.name} can open this too, with the account you give here. You can share or limit it like any folder.</Text>
      </Form>
    </Dialog>
  );
}

function Change({ node, onClose }: { node: Entry; onClose: () => void }) {
  const client = useClient();
  const { data, error } = useAsk('get_settings', { ref: node.ref });
  const own = data?.own as Readonly<Record<string, unknown>> | null | undefined;
  return (
    <Dialog title={`How ${node.name} is connected`} stays onClose={onClose}>
      {own ? <Again node={node} own={own} client={client} onClose={onClose} /> : data || error ? <Text quiet>Only an Admin of {node.name} can see how it is connected.</Text> : <Loading />}
    </Dialog>
  );
}

function Again({ node, own, client, onClose }: { node: Entry; own: Readonly<Record<string, unknown>>; client: Client; onClose: () => void }) {
  const fields = fieldsOf(String(own.way));
  // It is the first thing to look at if the server is another one than before.
  const [start] = useState<Values>(() => ({ ...startOf(own), more: node.away?.trouble != null }));
  return (
    <Form
      fields={fields} start={start} does="Save" onCancel={onClose}
      onSave={async (values) => {
        try {
          await client.do('set_settings', { ref: node.ref, own: givenOf(values, fields) }, { quiet: true }).done;
          onClose();
          say('Saved. It works with this from now on.');
          return undefined;
        } catch (e) {
          return wrongIn(e, fields, values);
        }
      }}
    >
      <Text quiet>Another folder cannot take the place of this one. Connect that one as a new one. If you remove {node.name} from here, everything over there stays.</Text>
    </Form>
  );
}
