import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { NodeRecord } from '@node-black/client';
import { addStep, allSteps, freeId, moveStep, outOfOrder, readPlan, type Step, withStep } from '../src/model.ts';
import { type Names, sayError, sayStart, sayStep } from '../src/say.ts';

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
    'Add in bugs', 'For each of its files', 'Put name in inbox', 'send in a place you cannot open',
  ]);
  const start = { when: 'time' as const, first: 9, every: { unit: 'weeks', days: ['mon', 'thu'] } };
  assert.equal(sayStart(start, names, () => '9:00'), 'it is 9:00, and every week on Monday and Thursday');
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
