// A view as a form: what it asks, filled in right here, and which columns it
// asks for.

import { type Entry, nodeOf, refOf, useAsk, useClient } from '@node-black/client';
import { Act, ActRow, Canvas, Dialog, type Field as Asked, Form, Headline, List, Section, show, Strip, Switch, Text, type Values } from '@node-black/ui';
import { ListChecks } from 'lucide-react';
import { useState } from 'react';
import { forForm, isUndo } from './column-dialogs.tsx';
import { type Field, typed, type View } from './model.ts';
import type { ChangeView } from './view-bar.tsx';
import './table.css';

interface Question { field: string; type: string; label: string; must: boolean; help?: string; options?: { id: string; name: string }[]; many?: boolean; time?: boolean }
interface Kept { field: string; label?: string; help?: string; must?: boolean }

/** A question of the driver, as a field of a form. */
export function askedFrom({ field, type, label, must, help, options, many, time }: Question, people: readonly string[]): Asked {
  const some = options?.map((one) => one.id) ?? [];
  const holds: Asked['holds'] = type === 'one_of' || type === 'status' ? { one_of: some } : type === 'several_of' ? { many: { one_of: some } } : type === 'person' ? (many ? { many: 'user' } : 'user') : type === 'date' ? (time ? 'time' : 'date') : type === 'checkbox' ? 'bool' : ['number', 'money', 'percent', 'progress', 'rating'].includes(type) ? 'number' : 'text';
  return { id: field, name: label, holds, required: must, ...(help && { help }), ...(type === 'long_text' && { long: true }), ...(options && { options: Object.fromEntries(options.map((one) => [one.id, { name: one.name }])) }), ...(type === 'person' && { people }) };
}

export function FormView({ node, view, fields, people, may, change }: { node: string; view: View; fields: readonly Field[]; people: readonly string[]; may: boolean; change: ChangeView }) {
  const client = useClient();
  const ref = refOf(nodeOf(node)) as Entry['ref'];
  const { data, error } = useAsk('call', { ref, action: 'show_form', input: { view: view.id } });
  const [thanks, setThanks] = useState<string | null>(null);
  const form = data?.reply as { name: string; intro?: string; questions: Question[] } | undefined;
  if (error) return <Strip tone="quiet" title="This form cannot be filled in.">{error.message}</Strip>;
  if (!form) return null;
  // Files and rows of other tables need more than a form has.
  const asked = form.questions.filter((one) => !['files', 'relation', 'link'].includes(one.type)).map((one) => askedFrom(one, people));
  return (
    <>
      <Canvas reason="What a form is about stands apart from its first question" label={form.name}>
        <div className="tb-form-top"><Headline>{form.name}</Headline>{form.intro && <Text>{form.intro}</Text>}</div>
      </Canvas>
      {thanks !== null ? (
        <><Text>{thanks}</Text><ActRow><Act do={{ label: 'Fill in another', does: () => setThanks(null) }} /></ActRow></>
      ) : (
        <Form
          key={JSON.stringify(form.questions)} fields={asked} does="Send"
          onSave={async (values: Values) => {
            const given = Object.fromEntries(Object.entries(values).filter(([, value]) => value !== undefined && value !== null && value !== ''));
            const got = await forForm(client, node, 'fill_in', { view: view.id, values: given }, asked);
            if (!isUndo(got)) return got;
            setThanks(typeof view.fields.thanks === 'string' && view.fields.thanks !== '' ? view.fields.thanks : 'Thank you. It is in the table.');
            return undefined;
          }}
        />
      )}
      {may && !view.mine && <Section title="For whoever runs it" quiet><ActRow><Act do={{ label: 'What it asks', icon: ListChecks, does: () => askQuestions(view, fields, change) }} /></ActRow></Section>}
    </>
  );
}

function askQuestions(view: View, fields: readonly Field[], change: ChangeView): void {
  show((close) => <Questions view={view} fields={fields} change={change} onClose={close} />);
}
function Questions({ view, fields, change, onClose }: { view: View; fields: readonly Field[]; change: ChangeView; onClose: () => void }) {
  const can = fields.filter((one) => typed(one) && one.id !== 'done');
  // Without a list of its own, a form asks for everything that can be typed.
  const [asks, setAsks] = useState<readonly Kept[]>(() => (Array.isArray(view.fields.questions) ? (view.fields.questions as Kept[]) : can.map((one) => ({ field: one.id, ...(one.id === 'title' && { must: true }) }))));
  const keep = (next: readonly Kept[]) => { setAsks(next); change({ questions: next }); };
  return (
    <Dialog title="What it asks" onClose={onClose}>
      <List
        label="Questions" few={can.length}
        rows={can.map((one) => {
          const now = asks.find((each) => each.field === one.id);
          return { id: one.id, name: one.name, ...(now?.must && { aside: 'Must be answered' }), dim: !now, end: <Switch name="Asks" on={now !== undefined} onSwitch={(on) => keep(on ? [...asks, { field: one.id }] : asks.filter((each) => each.field !== one.id))} /> };
        })}
        acts={[{ id: 'question.must', label: 'Must be answered', on: ({ id }) => asks.find((one) => one.field === id)?.must === true, fits: ({ id }) => asks.some((one) => one.field === id), does: ({ id }) => keep(asks.map((one) => (one.field === id ? { ...one, must: one.must !== true } : one))) }]}
      />
    </Dialog>
  );
}
