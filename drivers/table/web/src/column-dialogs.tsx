// Making columns and changing them: the form for a new one, its settings, its
// type, and the choices people can pick in it.

import { type Client, nodeOf, Problem, refOf, useClient, useList, useRecords } from '@node-black/client';
import { Act, type Acts, count, Dialog, Form, List, say, show, Text, TINTS, type Values } from '@node-black/ui';
import { ArrowDown, ArrowUp, Circle, Palette, Pencil, Plus, Trash2 } from 'lucide-react';
import { useState } from 'react';
import { type Choice, type Field, type FieldType, readChoice } from './model.ts';
import { askColumn, columnChange, columnInput, startColumn, TYPES } from './setup.ts';

interface About { client: Client; ref: string; fields: readonly Field[] }
type Wrong = Readonly<Record<string, string>>;

/** Runs an action for a form. What is wrong stands next to the field it is
 * about, with everything that was filled in still there. About something the
 * form does not ask for, it stands at the top: it is never kept quiet.
 * @param asked The IDs of the fields in the form. */
export async function forForm(client: Client, ref: string, action: string, input: Record<string, unknown>, asked: readonly { id: string }[], on?: string): Promise<Wrong | { undo: () => void }> {
  const it = client.do('call', { ref: refOf(nodeOf(ref)), action, ...(on !== undefined && { on }), input }, { quiet: true });
  try {
    await it.done;
    return { undo: it.undo };
  } catch (e) {
    const field = e instanceof Problem && e.wrong.error === 'bad_input' ? (e.wrong.field === 'options' ? 'choices' : e.wrong.field) : '';
    const message = e instanceof Error ? e.message : String(e);
    // Beside its field nobody has to be told which one it is.
    const why = e instanceof Problem && e.wrong.error === 'bad_input' ? `${e.wrong.why.charAt(0).toUpperCase()}${e.wrong.why.slice(1)}` : message;
    return asked.some((one) => one.id === field) ? { [field]: why } : { '': message };
  }
}
export const isUndo = (one: Wrong | { undo: () => void }): one is { undo: () => void } => typeof (one as { undo?: unknown }).undo === 'function';

export const addColumn = (about: About, near: { after?: string; before?: string } = {}): void => { show((close) => <NewColumn {...about} near={near} onClose={close} />); };
function NewColumn({ client, ref: node, fields, near, onClose }: Omit<About, 'ref'> & { ref: string; near: { after?: string; before?: string }; onClose: () => void }) {
  const { items: tables } = useList('find', { kind: 'table' });
  const asked = askColumn(fields, tables.map((one) => ({ id: one.ref, name: one.ref === node ? 'This table' : one.name })));
  return (
    <Dialog title="New column" stays onClose={onClose}>
      <Form
        fields={asked} start={{ type: 'text' }} does="Add the column" onCancel={onClose}
        onSave={async (values) => {
          const got = await forForm(client, node, 'add_field', { ...columnInput(asked, values, values.type as FieldType), ...near }, asked);
          if (!isUndo(got)) return got;
          onClose();
          say(`${String(values.name)} is a column now`, got.undo);
          return undefined;
        }}
      />
    </Dialog>
  );
}

export const editColumn = (about: About, field: Field): void => { show((close) => <OldColumn {...about} field={field} onClose={close} />); };
function OldColumn({ client, ref: node, fields, field, onClose }: Omit<About, 'ref'> & { ref: string; field: Field; onClose: () => void }) {
  const { records } = useRecords(node, { kind: 'field' });
  const kept = records.find((one) => one.id === field.id)?.fields;
  if (!kept) return null;
  const asked = askColumn(fields, [], field);
  const start = startColumn(field, kept);
  return (
    <Dialog title={field.name} stays onClose={onClose}>
      <Form
        fields={asked} start={start} does="Save" onCancel={onClose}
        onSave={async (values) => {
          const change = columnChange(asked, values, start, field.type);
          const got = Object.keys(change).length === 0 ? undefined : await forForm(client, node, 'change_field', change, asked, field.id);
          if (got && !isUndo(got)) return got;
          onClose();
          if (got) say(`${field.name} is changed`, got.undo);
          return undefined;
        }}
      />
    </Dialog>
  );
}

/** What a new type does to the values that are there, before it does it. */
interface Preview { type: string; kept: number; lost: number; examples: readonly { title: string; was: string }[] }

export const changeType = (about: About, field: Field): void => { show((close) => <NewType {...about} field={field} onClose={close} />); };
function NewType({ client, ref: node, field, onClose }: Omit<About, 'ref' | 'fields'> & { ref: string; field: Field; onClose: () => void }) {
  const [seen, setSeen] = useState<Preview | null>(null);
  // These need more than a type, so they are made as a new column.
  const none: readonly string[] = ['relation', 'rollup', 'formula', 'link', 'status', 'counter', 'made_by', 'made_at', 'changed_by', 'changed_at', field.type];
  const types = Object.entries(TYPES).filter(([id]) => !none.includes(id));
  const look = async (type: string) => {
    const { reply } = await client.wire.run('call', { ref: refOf(nodeOf(node)), action: 'change_type', on: field.id, input: { type, preview: true } });
    setSeen({ type, ...(reply as Omit<Preview, 'type'>) });
  };
  return (
    <Dialog title={`Another type for ${field.name}`} stays onClose={onClose}>
      <Form
        fields={[{ id: 'type', name: 'Type', holds: { one_of: types.map(([id]) => id) }, required: true, options: Object.fromEntries(types) }]}
        does="Change the type" onCancel={onClose}
        onChange={(values: Values) => { if (typeof values.type === 'string' && values.type !== seen?.type) void look(values.type).catch(() => setSeen(null)); }}
        onSave={async (values) => {
          const got = await forForm(client, node, 'change_type', { type: values.type }, [{ id: 'type' }], field.id);
          if (!isUndo(got)) return got;
          onClose();
          say(`${field.name} is ${TYPES[values.type as FieldType].name.toLowerCase()} now`, got.undo);
          return undefined;
        }}
      >
        {seen && (seen.lost > 0
          ? <Text quiet>{`${count(seen.kept, 'value')} will fit. ${count(seen.lost, 'value')} will not, and stay as a text in their cell: ${[...new Set(seen.examples.map((one) => one.was))].slice(0, 5).join(', ')}`}</Text>
          : <Text quiet>{seen.kept === 0 ? 'Nothing is in this column yet.' : `All ${count(seen.kept, 'value')} will fit.`}</Text>)}
      </Form>
    </Dialog>
  );
}

const GROUPS = { todo: { name: 'To do' }, doing: { name: 'On its way' }, done: { name: 'Done' } };
const COLORS = Object.fromEntries(TINTS.map((one) => [one, { name: one[0]!.toUpperCase() + one.slice(1), tint: one }]));

export const editChoices = (about: Pick<About, 'client' | 'ref'>, field: Field): void => { show((close) => <Choices ref={about.ref} id={field.id} onClose={close} />); };
function Choices({ ref: node, id, onClose }: { ref: string; id: string; onClose: () => void }) {
  const client = useClient();
  const { records } = useRecords(node, { kind: 'field' });
  const fields = records.find((one) => one.id === id)?.fields;
  if (!fields) return null;
  const options = ((fields.options ?? []) as Record<string, unknown>[]).map(readChoice);
  const status = fields.type === 'status';
  const run = (action: string, input: Record<string, unknown>) => client.do('call', { ref: refOf(nodeOf(node)), action, on: id, input });
  const at = (one: Choice) => options.findIndex((each) => each.id === one.id);
  const ask = (one?: Choice) => show((close) => (
    <Dialog title={one ? one.name : 'New choice'} onClose={close}>
      <Form
        fields={[
          { id: 'name', name: 'Name', holds: 'text', required: true },
          { id: 'color', name: 'Color', holds: { one_of: TINTS }, options: COLORS },
          ...(status ? [{ id: 'group', name: 'Counts as', holds: { one_of: Object.keys(GROUPS) }, required: true, options: GROUPS }] : []),
        ]}
        start={{ name: one?.name ?? '', color: one?.tint ?? null, group: one?.group || (status ? 'doing' : null) }} does={one ? 'Save' : 'Add'} onCancel={close}
        onSave={async (values) => {
          const got = await forForm(client, node, one ? 'change_option' : 'add_option', { ...(one && { option: one.id }), name: values.name, color: values.color ?? '', ...(status && { group: values.group }) }, [{ id: 'name' }, { id: 'color' }, { id: 'group' }], id);
          if (!isUndo(got)) return got;
          close();
          return undefined;
        }}
      />
    </Dialog>
  ));
  const move = (one: Choice, by: 1 | -1) => { run('change_option', { option: one.id, after: (by === 1 ? options[at(one) + 1]?.id : options[at(one) - 2]?.id) ?? '' }); };
  const acts: Acts<Choice> = [
    { id: 'choice.edit', label: 'Edit', icon: status ? Pencil : Palette, does: ask },
    { id: 'choice.up', label: 'Move up', icon: ArrowUp, fits: (one) => at(one) > 0, does: (one) => move(one, -1) },
    { id: 'choice.down', label: 'Move down', icon: ArrowDown, fits: (one) => at(one) < options.length - 1, does: (one) => move(one, 1) },
    '-',
    { id: 'choice.remove', label: 'Remove', icon: Trash2, does: (one) => { say(`${one.name} is removed`, run('remove_option', { option: one.id }).undo); } },
  ];
  return (
    <Dialog title={`Choices for ${String(fields.name)}`} onClose={onClose} foot={<Act main do={{ label: 'Add a choice', icon: Plus, does: () => { ask(); } }} />}>
      {options.length === 0 ? <Text quiet>No choices yet.</Text> : (
        <List label="Choices" rows={options.map((one) => ({ ...one, ...(one.tint ? { tint: one.tint } : { icon: Circle }), ...(status && { aside: GROUPS[one.group as keyof typeof GROUPS]?.name ?? one.group }) }))} acts={acts} onOpen={ask} />
      )}
    </Dialog>
  );
}
