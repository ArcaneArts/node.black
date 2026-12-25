// Putting a form together: its questions in their order, and what is said around
// them.

import { plainly, useKinds, useSetup } from '@node-black/app';
import { type Client, type Entry, type NodeRecord, Problem, useClient } from '@node-black/client';
import { type Acts, ActMenu, Dialog, type Field, Form, List, Nothing, type Row, say, Section, show, Switch, useWords, type Values } from '@node-black/ui';
import { Copy, Pencil, Plus, Trash2 } from 'lucide-react';
import { useMemo, useState } from 'react';
import { type Question, readQuestion, type Type, TYPES } from './model.ts';
import { choicesFrom, condition, ifFrom, ifTo } from './setup.ts';
import { sayIf, TYPE } from './words.ts';

const chosen = (type: unknown): boolean => type === 'one_of' || type === 'several_of';

export function useQuestions(records: readonly NodeRecord[]): readonly Question[] {
  return useMemo(() => records.toSorted((a, b) => (String(a.fields.pos) < String(b.fields.pos) ? -1 : 1)).map(readQuestion), [records]);
}

/** What goes wrong stands next to its field, with everything still there. */
async function forForm(client: Client, node: Entry, action: string, on: string | null, input: Record<string, unknown>, fields: readonly Field[]): Promise<Readonly<Record<string, string>> | undefined> {
  const it = client.do('call', { ref: node.ref, action, on, input }, { quiet: true });
  try {
    await it.done;
  } catch (e) {
    if (e instanceof Problem && e.wrong.error === 'bad_input') {
      const { field, why } = e.wrong;
      const said = why.slice(0, 1).toUpperCase() + why.slice(1);
      const at = field === 'show' || field === 'need' ? `${field}_question` : field;
      return { [fields.some((one) => one.id === at) ? at : '']: said };
    }
    return { '': e instanceof Error ? e.message : String(e) };
  }
  return undefined;
}

export function Questions({ node, questions, may }: { node: Entry; questions: readonly Question[]; may: boolean }) {
  const client = useClient();
  const { weekday } = useWords();
  const { nameOf } = useKinds();
  const call = (action: string, on: string, input: Record<string, unknown> = {}) => client.do('call', { ref: node.ref, action, on, input });
  const byId = new Map(questions.map((one) => [one.id, one]));
  const edit = (question: Question) => show((close) => <Asking node={node} question={question} earlier={questions.slice(0, questions.findIndex((one) => one.id === question.id))} onClose={close} />);
  const acts: Acts<Row> = [
    { id: 'question.edit', label: 'Change', icon: Pencil, does: ({ id }) => { const one = byId.get(id); if (one) edit(one); } },
    { id: 'question.copy', label: 'Make a copy', icon: Copy, does: ({ id }) => {
      const one = byId.get(id);
      if (!one) return;
      const { id: _, type, options, ...rest } = one;
      client.do('call', { ref: node.ref, action: 'add_question', input: { ...rest, type, ...(options && { options: options.map((each) => each.name) }), after: id } });
    } },
    '-',
    { id: 'question.remove', label: 'Remove', icon: Trash2, does: ({ id }) => { const one = byId.get(id); const it = call('remove_question', id); say(`“${one?.label ?? 'It'}” is not asked any more`, it.undo); } },
  ];
  const rows = questions.map((one): Row => ({
    id: one.id, name: one.label, icon: TYPE[one.type].icon,
    note: [
      one.type === 'node' && one.kind ? nameOf({ kind: one.kind, name: '', link: null }) : TYPE[one.type].name,
      one.must && 'Has to be answered',
      one.options && one.options.map((each) => each.name).join(', '),
      one.show && `Only asked ${sayIf(one.show, questions, weekday)}`,
      one.need && `Has to be answered ${sayIf(one.need, questions, weekday)}`,
    ].filter(Boolean).join(' · '),
  }));
  if (questions.length === 0) return <Nothing title="Nothing is asked yet">{may ? 'Add the first question.' : 'Whoever makes this form has not added a question.'}</Nothing>;
  return (
    <List
      label="Questions" rows={rows} few={200} {...(may && { acts, onOpen: ({ id }: Row) => { const one = byId.get(id); if (one) edit(one); }, onPlace: ({ id }: Row, before: string | null) => call('move_question', id, before === null ? {} : { before }).done })}
    />
  );
}

/** "Add question", with what it can be. */
export function AddQuestion({ node, questions }: { node: Entry; questions: readonly Question[] }) {
  return (
    <ActMenu
      main label="Add question" icon={Plus} about="Add question" on={undefined}
      acts={TYPES.map((type) => ({ id: `add.${type}`, label: TYPE[type].name, icon: TYPE[type].icon, does: () => show((close) => <Asking node={node} question={{ id: '', label: '', type }} earlier={questions} onClose={close} />) }))}
    />
  );
}

function Asking({ node, question, earlier, onClose }: { node: Entry; question: Question; earlier: readonly Question[]; onClose: () => void }) {
  const client = useClient();
  const { drivers } = useSetup();
  const { nameOf } = useKinds();
  const fresh = question.id === '';
  const start: Values = {
    label: question.label, type: question.type, help: question.help ?? '', must: question.must === true, kind: question.kind ?? (fresh ? 'calendar' : null),
    options: (question.options ?? []).map((one) => one.name).join('\n'), ...ifTo(question.show, 'show'), ...ifTo(question.need, 'need'),
  };
  const [values, setValues] = useState<Values>(start);
  const type = values.type as Type;
  // What people keep apart and would choose between. Files are not chosen by name.
  const kinds = drivers.flatMap((one) => Object.entries(one.kinds)).filter(([, one]) => one.adds && 'name' in one.adds || one.adds && 'does' in one.adds && !one.adds.in).map(([id]) => id);
  const fields: Field[] = [
    { id: 'label', name: 'Question', holds: 'text', required: true },
    { id: 'type', name: 'Answered with', holds: { one_of: TYPES }, required: true, options: Object.fromEntries(TYPES.map((one) => [one, { name: TYPE[one].name }])) },
    ...(chosen(type) ? [{ id: 'options', name: 'Choices', holds: 'text' as const, long: true, required: true, help: 'One on each line' }] : []),
    ...(type === 'node' ? [{ id: 'kind', name: 'What to choose from', holds: { one_of: kinds }, required: true, options: Object.fromEntries(kinds.map((id) => [id, { name: nameOf({ kind: id, name: '', link: null }) }])), help: 'People see what they can open themselves. Whoever has only a link is not asked.' }] : []),
    { id: 'help', name: 'Help under it', holds: 'text' },
    { id: 'must', name: 'Has to be answered', holds: 'bool' },
    ...condition('show', 'Only ask it depending on', earlier, values),
    ...(values.must === true ? [] : condition('need', 'Has to be answered depending on', earlier, values)),
  ];
  return (
    <Dialog title={fresh ? 'Add question' : 'Change question'} stays onClose={onClose}>
      <Form
        fields={fields} start={start} does={fresh ? 'Add' : 'Save'} onCancel={onClose} onChange={setValues}
        onSave={async (now) => {
          const input = {
            label: now.label, type: now.type, help: now.help || null, must: now.must === true,
            options: chosen(now.type) ? choicesFrom(String(now.options ?? ''), question.options) : null, kind: now.type === 'node' ? now.kind : null,
            show: ifFrom(now, 'show', earlier), need: now.must === true ? null : ifFrom(now, 'need', earlier),
          };
          const wrong = await forForm(client, node, fresh ? 'add_question' : 'change_question', fresh ? null : question.id, input, fields);
          if (!wrong) onClose();
          return wrong;
        }}
      />
    </Dialog>
  );
}

/** What is said around the questions, and whether it takes answers. */
export function Around({ node, about }: { node: Entry; about: NodeRecord | undefined }) {
  const client = useClient();
  const { fields } = about ?? { fields: {} as NodeRecord['fields'] };
  const text = (name: string) => (typeof fields[name] === 'string' ? (fields[name] as string) : '');
  const closed = fields.closed === true;
  const words: Field[] = [
    { id: 'intro', name: 'What stands above it', holds: 'text', long: true },
    { id: 'thanks', name: 'Said once it is sent', holds: 'text', long: true, example: 'Thank you' },
    { id: 'closed_text', name: 'Said while it is closed', holds: 'text', long: true, example: 'It takes no answers any more.' },
  ];
  const edit = () => show((close) => (
    <Dialog title="What it says" stays onClose={close}>
      <Form fields={words} start={{ intro: text('intro'), thanks: text('thanks'), closed_text: text('closed_text') }} does="Save" onCancel={close} onSave={async (now) => {
        const wrong = await forForm(client, node, 'change_form', null, Object.fromEntries(words.map(({ id }) => [id, now[id] || null])), words);
        if (!wrong) close();
        return wrong;
      }} />
    </Dialog>
  ));
  return (
    <Section title="Around it" quiet>
      <Switch name="Takes answers" note={closed ? (text('closed_text') || 'It takes no answers any more.') : 'From everybody who can open it, and from whoever has a link'} on={!closed} onSwitch={(on) => { client.do('call', { ref: node.ref, action: 'change_form', input: { closed: !on } }); }} />
      <List label="What it says" onOpen={edit} rows={[{ id: 'words', name: 'What it says', icon: Pencil, note: plainly(text('intro')) || 'Nothing above the questions yet' }]} />
    </Section>
  );
}
