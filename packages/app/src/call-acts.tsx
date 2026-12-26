// Every action in a driver's manifest, as a menu entry with a form. A driver
// needs no code for these, and can bring something better where it matters.

import { type ActionDef, type Client, type Entry, type FieldDef, type Kind, Problem, targetOf, useAsk, useClient, useList } from '@node-black/client';
import { type Action, Dialog, type Field, Form, quoted, say, show, type Value } from '@node-black/ui';
import { useMemo } from 'react';
import { useSetup } from './setup.tsx';

const RANK = { read: 1, write: 2, admin: 3 } as const;
const NEEDS = { read: 'Read', write: 'Write', admin: 'Admin' } as const;

/** A field from a manifest, ready for `Form`. They use the same words. */
export const toField = (def: FieldDef, people: readonly string[]): Field => ({ id: def.id, name: def.name, holds: def.holds, required: def.required, people });

/** What a form gives, ready for the server. */
export const toInput = (values: Readonly<Record<string, Value | undefined>>): Record<string, unknown> => Object.fromEntries(Object.entries(values).filter(([, value]) => value !== undefined && value !== null && value !== ''));

/** Files are stored first, and an action gets the IDs of what was stored. What
 * was stored once is not sent again if something else was wrong. */
const blobs = new WeakMap<File, Promise<string>>();
async function stored(client: Client, value: unknown): Promise<unknown> {
  if (Array.isArray(value)) return Promise.all(value.map((one) => stored(client, one)));
  if (!(value instanceof File)) return value;
  const known = blobs.get(value) ?? client.do('upload', {}, { bytes: value, quiet: true }).done.then(({ id }) => id);
  blobs.set(value, known);
  known.catch(() => blobs.delete(value));
  return known;
}

/** Uses an action, after asking for whatever it needs. `on` is the ID of a
 * record, for an action that works on one. */
export function callAction({ client, kind, action, node, on, people = [], start = {} }: {
  client: Client;
  kind: Kind;
  action: ActionDef;
  node: Pick<Entry, 'ref' | 'name'>;
  on?: string;
  people?: readonly string[];
  start?: Readonly<Record<string, Value>>;
}): void {
  const call = (input: Record<string, unknown>, quiet = false) => client.do('call', { ref: node.ref, action: action.id, on: on ?? null, input }, { waits: action.can_wait, quiet });
  // "New branch: mine" says more than the name of the repository it is in.
  const named = action.input.find((one) => one.required && one.holds === 'text')?.id;
  const told = (it: ReturnType<typeof call>, values: Readonly<Record<string, unknown>> = {}) => {
    const name = named && typeof values[named] === 'string' ? values[named].trim() : '';
    say(`${action.name}: ${name && name.length <= 60 ? name : node.name}`, action.undo === 'automatic' ? it.undo : undefined);
  };
  if (action.input.length === 0) {
    told(call({}));
    return;
  }
  void kind;
  show((close) => (
    <Dialog title={action.name} stays={action.input.length > 1} onClose={close}>
      <Form
        fields={action.input.map((one) => toField(one, people))} start={start} does={action.name} onCancel={close}
        onSave={async (values) => {
          let it: ReturnType<typeof call>;
          try {
            const input = Object.entries(toInput(values)).map(async ([id, value]) => [id, await stored(client, value)] as const);
            it = call(Object.fromEntries(await Promise.all(input)), true);
            await it.done;
          } catch (e) {
            // What is wrong stands next to its field, with everything still there.
            if (e instanceof Problem && e.wrong.error === 'bad_input') return { [action.input.some((one) => e instanceof Problem && e.wrong.error === 'bad_input' && one.id === e.wrong.field) ? e.wrong.field : '']: e.message };
            return { '': e instanceof Error ? e.message : String(e) };
          }
          close();
          told(it, values);
          return undefined;
        }}
      />
    </Dialog>
  ));
}

/** The actions of every kind, for the menu of a node. */
export function useCallActs(): Action<Entry>[] {
  const client = useClient();
  const { data: manifests } = useAsk('kinds', {});
  const { items: users } = useList('avatars', {});
  const { drivers } = useSetup();
  return useMemo(() => {
    const people = users.map((one) => one.id);
    const menus = new Map(drivers.flatMap((one) => Object.entries(one.kinds)).map(([kind, { menu }]) => [kind, menu]));
    return (manifests ?? []).flatMap((one) => one.kinds).flatMap((kind) => kind.actions.filter((action) => action.on === null && !action.below && (menus.get(kind.id)?.includes(action.id) ?? true)).map((action): Action<Entry> => ({
      id: `${kind.id}.${action.id}`,
      label: action.name,
      fits: (on) => on.kind === kind.id && on.level !== null,
      not: (on) => (on.level && RANK[on.level] < RANK[action.needs] ? `Needs ${NEEDS[action.needs]}` : undefined),
      command: (on) => `nbk do ${quoted(targetOf(on))} ${action.id}${action.input.length > 0 ? ' …' : ''}`,
      does: (on) => callAction({ client, kind, action, node: on, people }),
    })));
  }, [client, manifests, users, drivers]);
}
