// Rules, as sentences and as a form: "When Status changes to Done, tell
// everybody". The driver can do more in one rule than the form asks for. Such a
// rule is shown as it is, and can be switched off, but not taken apart here.

import type { NodeRecord } from '@node-black/client';
import type { Field as Asked, Value as Said, Values } from '@node-black/ui';
import { choiceOf } from './change.ts';
import { readFilters, sayFilter } from './filters.ts';
import { type Field, typed, type Value, type View } from './model.ts';

/** Everybody, the Admins or a column of people by name, and one person as such. */
type Whom = string | { user?: string; field?: string };
interface Does { set?: string; to?: Value; tell?: Whom; text?: string; add?: Record<string, Value>; under?: boolean }
export interface Rule {
  id: string;
  name: string;
  on: boolean;
  when: 'added' | 'changed' | 'date' | 'enters';
  field: string;
  value: Value;
  days: number;
  at: string;
  view: string;
  /** Only rows that pass this. */
  only: unknown;
  does: readonly Does[];
  /** Why it did not work the last time. */
  trouble: string;
}

const text = (value: unknown): string => (typeof value === 'string' ? value : '');
export function readRule({ id, fields }: NodeRecord): Rule {
  const all = fields as Record<string, unknown>;
  return {
    id, name: text(all.name), on: all.on !== false, when: (text(all.when) || 'added') as Rule['when'], field: text(all.field), value: all.value ?? null,
    days: typeof all.days === 'number' ? all.days : 0, at: text(all.at), view: text(all.view), only: all.only ?? null, does: Array.isArray(all.do) ? (all.do as Does[]) : [], trouble: text(all.trouble),
  };
}

export interface Around {
  fields: readonly Field[];
  views: readonly View[];
  people: readonly { id: string; name: string }[];
}
const nameOf = (id: string, { fields }: Around): string => fields.find((one) => one.id === id)?.name ?? 'a column that is gone';
const listed = (value: Value): string[] => (Array.isArray(value) ? value.map(String) : value === null || value === undefined ? [] : [String(value)]);
function sayValue(id: string, value: Value, around: Around): string {
  const field = around.fields.find((one) => one.id === id);
  if (value === true || value === false) return value ? 'yes' : 'no';
  const said = listed(value).map((one) => (field && choiceOf(field, one)?.name) ?? (field?.type === 'person' ? (around.people.find((each) => each.id === one)?.name ?? one) : one));
  return said.join(', ') || 'nothing';
}
const whomOf = (tell: Whom): string => (typeof tell === 'string' ? tell : (tell.user ?? tell.field ?? ''));
function sayWhom(whom: Whom, around: Around): string {
  const tell = whomOf(whom);
  if (tell === 'everyone') return 'everybody';
  if (tell === 'admins') return 'the Admins';
  return around.fields.some((one) => one.id === tell) ? `whoever is in ${nameOf(tell, around)}` : (around.people.find((one) => one.id === tell)?.name ?? 'somebody who is gone');
}
/** Which rows it is for, if not all of them. */
function sayOnly({ only }: Rule, { fields, people }: Around): string {
  if (only === null) return '';
  const some = readFilters(only)?.some;
  if (!some) return ', only for some rows';
  return `, only where: ${some.map((one) => sayFilter(one, fields, (id) => people.find((each) => each.id === id)?.name ?? 'somebody')).join(', ')}`;
}
export const sayWhen = (rule: Rule, around: Around): string => sayTime(rule, around) + sayOnly(rule, around);
function sayTime({ when, field, value, days, at, view }: Rule, around: Around): string {
  switch (when) {
    case 'added': return 'When a row is added';
    case 'changed': return `When ${nameOf(field, around)} changes${value === null ? '' : ` to ${sayValue(field, value, around)}`}`;
    case 'enters': return `When a row comes into ${around.views.find((one) => one.id === view)?.name ?? 'a view that is gone'}`;
    case 'date': return `${days === 0 ? 'On' : `${Math.abs(days)} ${Math.abs(days) === 1 ? 'day' : 'days'} ${days < 0 ? 'before' : 'after'}`} ${nameOf(field, around)}${at ? ` at ${at}` : ''}`;
  }
}
const sayDoes = (one: Does, around: Around): string =>
  one.set !== undefined ? `set ${nameOf(one.set, around)} to ${sayValue(one.set, one.to, around)}`
    : one.tell !== undefined ? `tell ${sayWhom(one.tell, around)}${one.text ? ` “${one.text}”` : ''}`
      : `add ${one.under ? 'a subtask' : 'a row'} “${text(one.add?.title)}”`;
const then = (rule: Rule, around: Around): string => rule.does.map((one) => sayDoes(one, around)).join(', and ') || 'do nothing';
/** The whole rule in one sentence. */
export const sayRule = (rule: Rule, around: Around): string => `${sayWhen(rule, around)}, ${then(rule, around)}`;
/** Only what it does, as a line of its own. */
export const sayThen = (rule: Rule, around: Around): string => { const said = then(rule, around); return said[0]!.toUpperCase() + said.slice(1); };

const settable = (field: Field): boolean => typed(field) && !['relation', 'link', 'files'].includes(field.type);
/** How the value of a field is asked for, once for each way to choose one. */
const askValue = (prefix: string, name: string, fields: readonly Field[], people: Around['people'], of: (values: Values) => Said | undefined, required: boolean): Asked[] => [
  ...fields.filter((one) => one.options.length > 0).map((one): Asked => ({
    id: `${prefix} ${one.id}`, name, holds: { one_of: one.options.map((each) => each.id) }, required, when: (values) => of(values) === one.id,
    options: Object.fromEntries(one.options.map((each) => [each.id, { name: each.name, ...(each.tint && { tint: each.tint }) }])),
  })),
  { id: `${prefix} person`, name, holds: 'user', people: people.map((one) => one.id), required, when: (values) => fields.some((one) => one.id === of(values) && one.type === 'person') },
  { id: `${prefix} text`, name, holds: 'text', required, when: (values) => fields.some((one) => one.id === of(values) && one.options.length === 0 && one.type !== 'person') },
];
const valueOf = (prefix: string, id: string, fields: readonly Field[], values: Values): Value => {
  const field = fields.find((one) => one.id === id);
  if (!field) return null;
  return values[field.options.length > 0 ? `${prefix} ${id}` : field.type === 'person' ? `${prefix} person` : `${prefix} text`] ?? null;
};
const inForm = (prefix: string, id: string, fields: readonly Field[], value: Value): Values => {
  const field = fields.find((one) => one.id === id);
  if (!field || value === null || value === undefined) return {};
  return { [field.options.length > 0 ? `${prefix} ${id}` : field.type === 'person' ? `${prefix} person` : `${prefix} text`]: (Array.isArray(value) ? value[0] : value) as Said };
};

const WHEN = { added: { name: 'A row is added' }, changed: { name: 'A column changes' }, date: { name: 'A date comes' }, enters: { name: 'A row comes into a view' } };
const DOES = { tell: { name: 'Tell somebody' }, set: { name: 'Set a column' }, add: { name: 'Add a row' } };
const named = (all: readonly { id: string; name: string }[]) => Object.fromEntries(all.map((one) => [one.id, { name: one.name }]));

export function askRule({ fields, views, people }: Around): Asked[] {
  const [set, dates, persons] = [fields.filter(settable), fields.filter((one) => one.type === 'date'), fields.filter((one) => one.type === 'person')];
  const is = (id: string, value: string) => (values: Values) => values[id] === value;
  const whom = [{ id: 'everyone', name: 'Everybody' }, { id: 'admins', name: 'The Admins' }, ...persons.map((one) => ({ id: one.id, name: `Whoever is in ${one.name}` })), ...people];
  return [
    { id: 'when', name: 'When', holds: { one_of: Object.keys(WHEN) }, required: true, options: WHEN },
    { id: 'field', name: 'Column', holds: { one_of: fields.map((one) => one.id) }, required: true, options: named(fields), when: is('when', 'changed') },
    ...askValue('to', 'Only if it becomes', fields, people, (values) => (values.when === 'changed' ? values.field : undefined), false),
    { id: 'date', name: 'Date', holds: { one_of: dates.map((one) => one.id) }, required: true, options: named(dates), when: is('when', 'date') },
    { id: 'days', name: 'Days after it', holds: 'number', help: 'With a minus for days before.', when: is('when', 'date') },
    { id: 'at', name: 'At', holds: 'text', example: '09:00', when: is('when', 'date') },
    { id: 'view', name: 'View', holds: { one_of: views.map((one) => one.id) }, required: true, options: named(views), when: is('when', 'enters') },
    { id: 'does', name: 'Then', holds: { one_of: Object.keys(DOES) }, required: true, options: DOES },
    { id: 'whom', name: 'Whom', holds: { one_of: whom.map((one) => one.id) }, required: true, options: named(whom), when: is('does', 'tell') },
    { id: 'text', name: 'What', holds: 'text', required: true, example: '{Title} is done', help: 'The name of a column in braces becomes what is in it. {when} is the day a date rule waited for.', when: is('does', 'tell') },
    { id: 'set', name: 'Column to set', holds: { one_of: set.map((one) => one.id) }, required: true, options: named(set), when: is('does', 'set') },
    ...askValue('set', 'To', set, people, (values) => (values.does === 'set' ? values.set : undefined), true),
    { id: 'title', name: 'Its name', holds: 'text', required: true, example: 'Check {Title}', when: is('does', 'add') },
    { id: 'under', name: 'As a subtask', holds: 'bool', when: is('does', 'add') },
  ];
}

/** What the form says, for the driver. */
export function ruleFrom(values: Values, around: Around): Record<string, unknown> {
  const { fields } = around;
  const [when, does] = [String(values.when), String(values.does)];
  const whom = String(values.whom);
  const act: Does = does === 'tell' ? { tell: around.people.some((one) => one.id === whom) && !fields.some((one) => one.id === whom) ? { user: whom } : whom, text: String(values.text ?? '') }
    : does === 'set' ? { set: String(values.set), to: valueOf('set', String(values.set), fields, values) }
      : { add: { title: String(values.title ?? '') }, ...(values.under === true && { under: true }) };
  const rule = {
    when, do: [act],
    // Said for each kind of rule, so nothing of an older one stays behind.
    field: when === 'changed' ? String(values.field) : when === 'date' ? String(values.date) : null,
    value: when === 'changed' ? valueOf('to', String(values.field), fields, values) : null,
    days: when === 'date' ? Number(values.days ?? 0) : null, at: when === 'date' ? text(values.at) || '09:00' : null, view: when === 'enters' ? String(values.view) : null,
  };
  const sentence = sayRule(readRule({ kind: 'rule', id: '', fields: rule as unknown as NodeRecord['fields'] }), around);
  // Braces stand for a column, so no name may have them.
  return { ...rule, name: sentence.replace(/[{}]/g, '').slice(0, 120) };
}

/** Undefined for a rule that says more than the form asks for. */
export function formOfRule(rule: Rule, { fields }: Around): Values | undefined {
  const [act, more] = rule.does;
  if (!act || more || rule.only !== null || Object.keys(act.add ?? {}).some((key) => key !== 'title') || (Array.isArray(rule.value) && rule.value.length > 1) || (Array.isArray(act.to) && act.to.length > 1)) return undefined;
  return {
    when: rule.when, ...(rule.when === 'changed' && { field: rule.field, ...inForm('to', rule.field, fields, rule.value) }), ...(rule.when === 'date' && { date: rule.field, days: rule.days, at: rule.at }), ...(rule.when === 'enters' && { view: rule.view }),
    ...(act.tell !== undefined ? { does: 'tell', whom: whomOf(act.tell), text: act.text ?? '' } : act.set !== undefined ? { does: 'set', set: act.set, ...inForm('set', act.set, fields, act.to) } : { does: 'add', title: text(act.add?.title), under: act.under === true }),
  };
}
