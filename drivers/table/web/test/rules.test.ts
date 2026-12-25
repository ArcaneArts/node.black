import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { NodeRecord } from '@node-black/client';
import type { Values } from '@node-black/ui';
import type { Field, FieldType, View } from '../src/model.ts';
import { type Around, askRule, formOfRule, readRule, ruleFrom, sayRule } from '../src/rules.ts';
import manifest from '../stand-in/manifest.json' with { type: 'json' };

const field = (id: string, type: FieldType, options: string[] = []): Field => ({
  id, name: id[0]!.toUpperCase() + id.slice(1), type, options: options.map((one) => ({ id: one.toLowerCase(), name: one, tint: undefined, group: '' })), many: false, time: false, range: false, currency: '', digits: undefined, max: 5, prefix: '', to: '', mirror: false, show: '', gives: '', error: undefined, main: false, note: '', removed: false,
});
const AROUND: Around = { fields: [field('title', 'text'), field('status', 'status', ['Doing', 'Done']), field('due', 'date'), field('owner', 'person'), field('sum', 'formula')], views: [{ id: 'v1', name: 'Fires' } as View], people: [{ id: 'dana', name: 'Dana' }] };
const rule = (fields: Record<string, unknown>) => readRule({ kind: 'rule', id: 'r', fields: fields as NodeRecord['fields'] });

test('rules as sentences', () => {
  const says: [Record<string, unknown>, string][] = [
    [{ when: 'changed', field: 'status', value: 'done', do: [{ tell: 'everyone', text: '{Title} is done' }] }, 'When Status changes to Done, tell everybody “{Title} is done”'],
    [{ when: 'date', field: 'due', days: -2, at: '09:00', do: [{ tell: 'owner', text: 'Soon' }] }, '2 days before Due at 09:00, tell whoever is in Owner “Soon”'],
    [{ when: 'date', field: 'due', days: 0, do: [{ set: 'owner', to: 'dana' }] }, 'On Due, set Owner to Dana'],
    [{ when: 'enters', view: 'v1', do: [{ add: { title: 'Look at {Title}' }, under: true }, { tell: 'admins' }] }, 'When a row comes into Fires, add a subtask “Look at {Title}”, and tell the Admins'],
    [{ when: 'date', field: 'due', days: 0, at: '09:00', only: { field: 'done', is: 'is', value: false }, do: [{ tell: 'owner', text: 'Due' }] }, 'On Due at 09:00, only where: Not done yet, tell whoever is in Owner “Due”'],
    [{ when: 'added', only: { not: { field: 'due', is: 'empty' } }, do: [{ tell: 'admins' }] }, 'When a row is added, only for some rows, tell the Admins'],
    [{ when: 'changed', field: 'gone', do: [{ tell: 'nobody' }] }, 'When a column that is gone changes, tell somebody who is gone'],
  ];
  for (const [one, text] of says) assert.equal(sayRule(rule(one), AROUND), text);
});

test('a rule goes through the form and comes back the same', () => {
  const all: Values[] = [
    { when: 'changed', field: 'status', 'to status': 'done', does: 'tell', whom: 'everyone', text: 'Done' },
    { when: 'changed', field: 'owner', does: 'set', set: 'status', 'set status': 'doing' },
    { when: 'date', date: 'due', days: -1, at: '08:00', does: 'set', set: 'owner', 'set person': 'dana' },
    { when: 'enters', view: 'v1', does: 'add', title: 'Look', under: true },
    { when: 'added', does: 'tell', whom: 'dana', text: 'New: {Title}' },
  ];
  for (const one of all) assert.deepEqual(formOfRule(rule(ruleFrom(one, AROUND)), AROUND), one);
});

test('one person is told as a person, and a column as a column', () => {
  const tell = (whom: string) => (ruleFrom({ when: 'added', does: 'tell', whom, text: 'x' }, AROUND).do as { tell: unknown }[])[0]?.tell;
  assert.deepEqual([tell('dana'), tell('owner'), tell('everyone')], [{ user: 'dana' }, 'owner', 'everyone']);
  assert.equal(sayRule(rule({ when: 'added', do: [{ tell: { user: 'dana' }, text: 'x' }] }), AROUND), 'When a row is added, tell Dana “x”');
});

test('its name is one the driver takes', () => {
  assert.equal(ruleFrom({ when: 'added', does: 'tell', whom: 'admins', text: 'New: {Title}' }, AROUND).name, 'When a row is added, tell the Admins “New: Title”');
});

test('a rule that says more than the form is not taken apart', () => {
  const plain = { when: 'added', do: [{ tell: 'admins', text: 'x' }] };
  assert.ok(formOfRule(rule(plain), AROUND));
  assert.equal(formOfRule(rule({ ...plain, only: { field: 'due', is: 'empty' } }), AROUND), undefined);
  assert.equal(formOfRule(rule({ ...plain, do: [...plain.do, { set: 'status', to: 'done' }] }), AROUND), undefined);
  assert.equal(formOfRule(rule({ ...plain, do: [{ add: { title: 'x', owner: 'dana' } }] }), AROUND), undefined);
});

test('the driver knows everything a rule sends, and what is worked out cannot be set', () => {
  const known = new Set(manifest.kinds[0]!.actions.find((one) => one.id === 'add_rule')!.input.map((one) => one.id));
  assert.deepEqual(Object.keys(ruleFrom({ when: 'added', does: 'add', title: 'x' }, AROUND)).filter((id) => !known.has(id)), []);
  const set = askRule(AROUND).find((one) => one.id === 'set')!.holds as { one_of: string[] };
  assert.deepEqual(set.one_of, ['title', 'status', 'due', 'owner']);
});
