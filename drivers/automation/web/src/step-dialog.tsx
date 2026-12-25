// One step. An action of any node becomes a form by itself, from its manifest.

import type { ActionDef } from '@node-black/client';
import { Act, Dialog, type Field, Form, PickOne, show, Text, type Values } from '@node-black/ui';
import { type ReactNode, useState } from 'react';
import { fieldsOf, inputOf, startOf } from './ask.ts';
import type { Does, Step } from './model.ts';
import type { Picked } from './start-dialog.tsx';
import type { Put } from './values.ts';

export interface AskStep {
  step: Step;
  isNew: boolean;
  /** The place it uses now, if this person can open it. */
  at: Picked | null;
  puts: readonly Put[];
  /** Records it can be used on. */
  things: readonly Put[];
  /** Whether files can have come with what started it. */
  files: boolean;
  people: readonly string[];
  pick: (does: Does, done: (to: Picked) => void) => void;
  onSave: (step: Step) => void;
}

const TITLES: Partial<Record<Does, string>> = { call: 'Do something', create: 'Put a file somewhere', move: 'Move it', comment: 'Write a comment', tell: 'Tell somebody', wait: 'Wait', trash: 'Put it in the trash' };
const RANK = { read: 1, write: 2, admin: 3 } as const;

export const openStep = (ask: AskStep): void => { show((close) => <StepDialog {...ask} close={close} />); };

function StepDialog(ask: AskStep & { close: () => void }): ReactNode {
  const { step, isNew, close } = ask;
  return (
    <Dialog title={TITLES[step.does] ?? 'A step'} stays onClose={close}>
      {step.does === 'call' ? <Call {...ask} /> : step.does === 'create' ? <Create {...ask} /> : <Plain {...ask} does={isNew ? 'Add' : 'Save'} />}
    </Dialog>
  );
}

/** What a step has besides the input of its action. No input is called like this,
 * because the names of a driver never begin with a line. */
const CALLED = '_title';
const USED_ON = '_on';
const TITLE: Field = { id: CALLED, name: 'What to call this step', holds: 'text', help: 'Left out, it is described by what it does' };
const titled = (step: Step, title: unknown): Step => {
  const { title: _, ...rest } = step;
  return title ? { ...rest, title: String(title) } : rest;
};

/** An action of some node. */
function Call({ step, isNew, at, puts, things, files, people, pick, onSave, close }: AskStep & { close: () => void }): ReactNode {
  const [place, setPlace] = useState(at);
  const [chosen, setChosen] = useState<string | null>(at ? step.action ?? null : null);
  // It never has more than Write, and an action for reading does nothing here.
  const all = (place?.kind?.actions ?? []).filter((one) => RANK[one.needs] < RANK.admin && !one.below && !one.stands);
  const action: ActionDef | undefined = all.find((one) => one.id === chosen);
  const before = place?.ref === step.at && action?.id === step.action ? step.input ?? {} : {};
  return (
    <>
      <Act do={{ label: place ? `In ${place.name}` : 'Choose where', does: () => pick('call', (to) => { setPlace(to); setChosen(null); }) }} />
      {place && <PickOne label="What to do" value={chosen} onPick={setChosen} options={all.map((one) => ({ id: one.id, name: one.name }))} />}
      {place && action && (
        <Form
          key={`${place.ref} ${action.id}`} does={isNew ? 'Add' : 'Save'} onCancel={close}
          start={{ ...startOf(action, before), ...(step.on && { [USED_ON]: step.on }), ...(step.title && { [CALLED]: step.title }) }}
          fields={[
            ...(action.on ? [{ id: USED_ON, name: `Which ${action.on.replaceAll('_', ' ')}`, holds: 'text' as const, required: true, puts: things }] : []),
            ...fieldsOf(action, before, puts, people, files),
            TITLE,
          ]}
          onSave={({ [USED_ON]: on, [CALLED]: title, ...values }: Values) => {
            onSave(titled({ id: step.id, does: 'call', at: place.ref, action: action.id, ...(on && { on: String(on) }), input: inputOf(action, before, values) }, title));
            close();
          }}
        />
      )}
      {place && all.length === 0 && <Text quiet>There is nothing to do in {place.name}.</Text>}
    </>
  );
}

/** A new file: the ones that came with something, or a text. */
function Create({ step, isNew, at, puts, files, pick, onSave, close }: AskStep & { close: () => void }): ReactNode {
  const [place, setPlace] = useState(at);
  const each = step.file !== undefined;
  return (
    <>
      <Act do={{ label: place ? `In ${place.name}` : 'Choose a folder', does: () => pick('create', setPlace) }} />
      {place && (
        <Form
          does={isNew ? 'Add' : 'Save'} onCancel={close}
          start={{ name: step.name ?? (each ? '{each.name}' : ''), text: step.text ?? '', ...(step.title && { [CALLED]: step.title }) }}
          fields={[
            { id: 'name', name: 'Name', holds: 'text', required: true, puts, example: 'notes.md' },
            ...(each ? [] : [{ id: 'text', name: 'Text', holds: 'text' as const, long: true, puts }]),
            TITLE,
          ]}
          onSave={({ name, text, [CALLED]: title }) => {
            onSave(titled({ id: step.id, does: 'create', at: place.ref, name: String(name), ...(each ? { file: step.file } : { text: String(text ?? '') }) }, title));
            close();
          }}
        />
      )}
      {!files && each && <Text quiet>Nothing that starts this has files.</Text>}
    </>
  );
}

const UNITS = { minutes: { name: 'Minutes' }, hours: { name: 'Hours' }, days: { name: 'Days' }, weeks: { name: 'Weeks' } };

/** The steps that need no place, or that work on what started it. */
function Plain({ step, puts, things, people, onSave, close, does }: AskStep & { close: () => void; does: string }): ReactNode {
  const fields: Partial<Record<Does, Field[]>> = {
    comment: [{ id: 'at', name: 'On what', holds: 'text', required: true, puts: things }, { id: 'text', name: 'Comment', holds: 'text', long: true, required: true, puts }],
    tell: [{ id: 'who', name: 'Whom', holds: { many: 'user' }, required: true, people, help: 'They get a notice, if they can open this automation' }, { id: 'text', name: 'What to say', holds: 'text', long: true, required: true, puts }],
    wait: [{ id: 'n', name: 'How long', holds: 'number', required: true }, { id: 'unit', name: 'Unit', holds: { one_of: Object.keys(UNITS) }, required: true, options: UNITS }],
    trash: [{ id: 'at', name: 'What', holds: 'text', required: true, puts: things }],
  };
  const known = Object.fromEntries(Object.entries(step).filter(([, value]) => ['string', 'number'].includes(typeof value) || Array.isArray(value))) as Values;
  return (
    <Form
      does={does} onCancel={close} start={{ ...known, ...(step.title && { [CALLED]: step.title }) }} fields={[...(fields[step.does] ?? []), TITLE]}
      onSave={({ [CALLED]: title, ...values }) => {
        const now = Object.fromEntries((fields[step.does] ?? []).map(({ id }) => [id, values[id]]));
        onSave(titled({ ...step, ...now } as Step, title));
        close();
      }}
    />
  );
}
