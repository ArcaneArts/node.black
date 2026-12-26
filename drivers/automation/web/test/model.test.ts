import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { ActionDef, NodeRecord } from '@node-black/client';
import { fieldsOf, inputOf, startOf } from '../src/ask.ts';
import { addStep, allSteps, freeId, moveStep, outOfOrder, readPlan, type Step, withStep } from '../src/model.ts';
import { type Names, sayCond, sayError, sayInput, sayStart, sayStep, sayValue } from '../src/say.ts';
import { type KindsAt, putsBefore, thingsBefore } from '../src/values.ts';

const step = (id: string, pos: number, fields: Record<string, unknown>): NodeRecord => ({ kind: 'step', id, fields: { pos, ...fields } });
const RECORDS: NodeRecord[] = [
  step('tell', 2, { does: 'call', at: 'node:team', action: 'send', input: { text: 'New: {row|link}' } }),
  step('file', 0, { inside: 'files', does: 'create', at: 'node:inbox', name: '{each.name}', file: '{each}' }),
  { kind: 'start', id: 'start', fields: { when: 'happens', at: 'node:support', what: 'added', record: 'message', only: [{ what: '{start.attached}', is: 'filled' }], places: ['node:support'], on: true, behind: { user: 'dana', stopped: null } } },
  step('row', 0, { does: 'call', at: 'node:bugs', action: 'add', input: { title: '{start.subject}' } }),
  step('files', 1, { does: 'for_each', over: '{start.attached}' }),
];
const names: Names = {
  place: (ref) => ({ 'node:support': 'support', 'node:bugs': 'bugs', 'node:inbox': 'inbox' })[ref],
  action: (_, action) => ({ add: 'Add' })[action],
  person: (id) => ({ dana: 'Dana' })[id],
};

test('steps in steps come back in their order', () => {
  const plan = readPlan(RECORDS);
  assert.ok(plan);
  assert.deepEqual(plan.steps.map((one) => one.id), ['row', 'files', 'tell']);
  assert.deepEqual(allSteps(plan.steps).map((one) => one.id), ['row', 'files', 'file', 'tell']);
  assert.equal(plan.on, true);
  // What the driver works out is not sent back to it.
  assert.deepEqual(Object.keys(plan.start), ['when', 'at', 'what', 'record', 'only']);
  assert.equal(readPlan([]), null);
});

test('it reads as a sentence', () => {
  const plan = readPlan(RECORDS);
  assert.ok(plan);
  assert.equal(sayStart(plan.start, names, String), 'a message arrives in support, if its files is there');
  assert.deepEqual(allSteps(plan.steps).map((one) => sayStep(one, names)), [
    'Add in bugs', 'For each of its files', 'Keep each of them in inbox', 'send in a place you cannot open',
  ]);
  // What it passes on, also to a place that this person cannot open.
  assert.deepEqual(allSteps(plan.steps).map((one) => sayInput(one, names)), ['title: subject', '', '', 'text: New: a link to what was made']);
  assert.equal(sayInput({ id: 's', does: 'call', at: 'node:bugs', action: 'close', on: '{start.ref}', input: { why: '', to: null } }, names), 'On it');
  const start = { when: 'time' as const, first: 9, every: { unit: 'weeks', days: ['mon', 'thu'] } };
  assert.equal(sayStart(start, names, () => '9:00'), 'it is 9:00 on a Monday or Thursday');
  assert.equal(sayStart({ ...start, every: { unit: 'weeks', days: ['mon', 'tue', 'wed', 'thu', 'fri'] } }, names, () => 'Wed 9:00', () => '9:00'), 'it is 9:00 on a working day');
  assert.equal(sayStart({ ...start, every: { n: 2, unit: 'weeks', days: ['mon'] } }, names, () => 'Mon 9:00', () => '9:00'), 'it is Mon 9:00, and every 2 weeks on Monday');
  assert.equal(sayCond({ what: '{due}', is: 'below', value: '{run.at|date}' }), 'what was made is before the day it runs');
  assert.equal(sayCond({ what: 'due', is: 'below', value: '{run.at}' }), 'due is before the day it runs');
  const quoted: Step = { id: 's', does: 'create', at: 'node:inbox', name: 'x', text: '{start.name} wrote:\n\n> {start.start}\n\n{start|link}' };
  assert.equal(sayInput(quoted, { ...names, field: (id) => ({ name: 'From', start: 'How it starts' })[id] }), 'Text: from wrote: how it starts a link to it');
  assert.equal(sayValue('Late, {late|count} in all: {late.title}'), 'Late, how many in all: title');
  assert.equal(sayStep({ id: 's', does: 'tell', who: 'dana', text: 'Hi' }, names), 'Tell Dana: Hi');
  assert.equal(sayError('bad_input', 'due_date'), 'due date was not accepted');
});

test('steps are changed, moved and removed wherever they are', () => {
  const steps = readPlan(RECORDS)?.steps ?? [];
  const wait: Step = { id: freeId(steps), does: 'wait', n: 1, unit: 'days' };
  assert.deepEqual(allSteps(addStep(steps, wait, 'files')).map((one) => one.id), ['row', 'files', 'file', 's1', 'tell']);
  assert.deepEqual(allSteps(withStep(steps, 'file', () => null)).map((one) => one.id), ['row', 'files', 'tell']);
  assert.deepEqual(moveStep(steps, 'tell', -1).map((one) => one.id), ['row', 'tell', 'files']);
  assert.deepEqual(moveStep(steps, 'row', -1).map((one) => one.id), ['row', 'files', 'tell']);
});

test('a step that uses a later one is found before it is saved', () => {
  const steps = readPlan(RECORDS)?.steps ?? [];
  assert.equal(outOfOrder(steps), null);
  assert.equal(outOfOrder(moveStep(moveStep(steps, 'row', 1), 'row', 1))?.needs, 'row');
  assert.equal(outOfOrder(withStep(steps, 'row', () => null))?.step.id, 'tell');
});

const SEND = { input: [
  { id: 'text', name: 'Message, in Markdown', holds: 'text', required: true },
  { id: 'due', name: 'Due', holds: 'date', required: false },
  { id: 'state', name: 'State', holds: { one_of: ['New', 'Done'] }, required: false },
  { id: 'who', name: 'Who', holds: { many: 'user' }, required: false },
  { id: 'files', name: 'Files', holds: { many: 'blob' }, required: false },
  { id: 'odd', name: 'Odd', holds: 'any', required: false },
] } as unknown as Pick<ActionDef, 'input'>;

test('an action becomes a form with values, and comes back the same', () => {
  const input = { text: 'New: {row|link}', state: 'New', who: ['dana'], files: { files: '{start.attached}' }, odd: { a: 1 } };
  const fields = fieldsOf(SEND, input, [{ text: '{x}', name: 'X', group: 'x' }], ['dana'], true);
  assert.deepEqual(fields.map((one) => [one.id, one.holds]), [['text', 'text'], ['due', 'text'], ['state', { one_of: ['New', 'Done'] }], ['who', { many: 'user' }], ['files', 'bool']]);
  assert.deepEqual([fields[0]?.name, fields[0]?.long, fields[0]?.puts?.length], ['Message', true, 1]);
  assert.deepEqual(inputOf(SEND, input, startOf(SEND, input)), input);
  // Of many, only those that matter are in sight.
  const many = { input: [...SEND.input, ...['a', 'b', 'c', 'd'].map((id) => ({ id, name: `${id}: like this`, holds: 'text', required: false }))] } as unknown as Pick<ActionDef, 'input'>;
  const shown = fieldsOf(many, { c: 'x' }, [], [], false);
  assert.deepEqual(shown.map((one) => one.id), ['text', 'due', 'state', 'who', 'a', 'c', '_more', 'b', 'd']);
  assert.deepEqual([shown[4]?.name, shown[4]?.help, shown.at(-1)?.when?.({}), shown.at(-1)?.when?.({ _more: true })], ['a', 'like this', false, true]);
  assert.deepEqual(inputOf(many, { c: 'x' }, { text: 'y', c: 'x', _more: true }), { text: 'y', c: 'x' });
  // A choice that is a value of something else is a text, so it is not lost.
  assert.equal(fieldsOf(SEND, { state: '{start.state}' }, [], [], false).find((one) => one.id === 'state')?.holds, 'text');
  assert.deepEqual(inputOf(SEND, {}, { text: 'x', due: '', files: false }), { text: 'x' });
});

test('a step can only use what is known before it', () => {
  const plan = readPlan(RECORDS);
  assert.ok(plan);
  const kinds = { 'node:support': { records: [{ id: 'message', fields: [{ id: 'subject', name: 'Subject', holds: 'text' }, { id: 'at', name: 'Arrived', holds: 'time' }, { id: 'files', name: 'Files', holds: 'any' }] }] } } as unknown as KindsAt;
  const of = (step?: string, inside?: string) => putsBefore(plan, kinds, names, step, inside).map((one) => one.text);
  assert.deepEqual(of('row'), ['{start.subject}', '{start.at|moment}', '{start|link}', '{run.at|day}']);
  assert.deepEqual(of('file', 'files'), ['{start.subject}', '{start.at|moment}', '{start|link}', '{row|link}', '{each.name}', '{each|link}', '{run.at|day}']);
  assert.ok(of().includes('{tell|link}') && !of('tell').includes('{tell|link}') && !of('tell').includes('{each.name}'));
  assert.deepEqual(thingsBefore(plan, names, 'files').map((one) => one.text), ['{start.ref}', '{row.ref}']);
});

test('conditions in others are said as well', () => {
  const about = (value: string) => ({ what: '{start.subject}', is: 'has', value });
  assert.equal(sayCond({ any: [about('booking'), about('same boat')] }), 'subject has "booking" or "same boat"');
  assert.equal(sayCond({ any: [about('booking'), { what: '{start.mine}', is: 'is', value: true }] }), 'subject has "booking" or it is mine');
  assert.equal(sayCond({ any: [about('a'), about('b'), about('{start.name}')] }), 'subject has "a", "b" or name');
  assert.equal(sayCond({ what: '{start.mine}', is: 'is_not', value: true }), 'it is not mine');
  assert.equal(sayCond({ none: [{ what: '{start.subject}', is: 'starts', value: 'Re:' }] }), 'subject does not start with "Re:"');
  assert.equal(sayCond({ none: [about('a'), { what: '{start.at}', is: 'empty' }] }), 'not: subject has "a" or at is empty');
});

test('nothing that a step passes on is left out', () => {
  const said = (more: Partial<Step>) => { const one = { id: 's', does: 'call', at: 'node:bugs', ...more } as Step; return `${sayStep(one, names)}. ${sayInput(one, names)}`; };
  // Somebody else wrote the step, and whoever turns it on lends it what they can open.
  assert.match(said({ action: 'add', input: { set: { note: '{late.0.salary}', more: [{ deep: '{start.phone}' }] } } }), /set: note salary, more deep phone/);
  assert.match(said({ action: 'add', input: { photo: { file: 'node:inbox' } } }), /photo: inbox/);
  assert.match(said({ action: 'add', input: { photos: { files: ['node:inbox', 'node:closed/a.pdf'] } } }), /photos: inbox and a file you cannot open/);
  assert.match(said({ does: 'write', file: { ref: 'node:support#message/m1', blob: 'b' } }), /With what is in: support/);
  assert.match(said({ does: 'create', name: 'a.txt', file: 'node:inbox' }), /Keep inbox in bugs\. Name: a\.txt/);
  assert.match(said({ does: 'create', name: 'x', kind: 'table', input: { template: 'empty' } }), /Kind: table, template: empty/);
  assert.match(said({ does: 'move', name: '{start.phone}' }), /Name: phone/);
  assert.match(said({ does: 'find', record: 'row', only: [{ what: '{each.salary}', is: 'above', value: 9 }] }), /Only if: salary is above 9/);
});
