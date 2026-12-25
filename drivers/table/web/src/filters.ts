// The filters of a view, as people put them together: which questions make sense
// for a column, what they ask for, and how they read in words. The driver knows
// more: groups in groups are kept as they are, and changed by whoever wrote them.

import type { Field as Asked, Values } from '@node-black/ui';
import { choiceOf } from './change.ts';
import type { Field, Value } from './model.ts';

export interface OneFilter { field: string; is: string; value?: Value }
export interface Filters { all: boolean; some: readonly OneFilter[] }

type Needs = 'nothing' | 'text' | 'number' | 'date' | 'period' | 'choice' | 'person';
interface Question { is: string; name: string; needs: Needs }
type Family = 'text' | 'number' | 'date' | 'choice' | 'several' | 'person' | 'yes' | 'other';

const EMPTY: readonly Question[] = [{ is: 'empty', name: 'is empty', needs: 'nothing' }, { is: 'filled', name: 'is not empty', needs: 'nothing' }];
const QUESTIONS: Readonly<Record<Family, readonly Question[]>> = {
  text: [{ is: 'has', name: 'has', needs: 'text' }, { is: 'has_not', name: 'does not have', needs: 'text' }, { is: 'is', name: 'is', needs: 'text' }, { is: 'is_not', name: 'is not', needs: 'text' }, ...EMPTY],
  number: [{ is: 'is', name: 'is', needs: 'number' }, { is: 'above', name: 'is above', needs: 'number' }, { is: 'below', name: 'is below', needs: 'number' }, { is: 'at_least', name: 'is at least', needs: 'number' }, { is: 'at_most', name: 'is at most', needs: 'number' }, ...EMPTY],
  date: [{ is: 'on', name: 'is on', needs: 'date' }, { is: 'before', name: 'is before', needs: 'date' }, { is: 'after', name: 'is after', needs: 'date' }, { is: 'in', name: 'is in', needs: 'period' }, ...EMPTY],
  choice: [{ is: 'any_of', name: 'is one of', needs: 'choice' }, { is: 'none_of', name: 'is none of', needs: 'choice' }, ...EMPTY],
  several: [{ is: 'any_of', name: 'has one of', needs: 'choice' }, { is: 'none_of', name: 'has none of', needs: 'choice' }, ...EMPTY],
  person: [{ is: 'any_of', name: 'is one of', needs: 'person' }, { is: 'none_of', name: 'is none of', needs: 'person' }, ...EMPTY],
  yes: [{ is: 'is', name: 'is', needs: 'nothing' }, { is: 'is_not', name: 'is not', needs: 'nothing' }],
  other: EMPTY,
};
const PERIODS: Readonly<Record<string, string>> = { week: 'This week', 'week+1': 'Next week', 'week-1': 'Last week', month: 'This month', 'month+1': 'Next month', 'month-1': 'Last month', year: 'This year' };

export function familyOf(field: Field): Family {
  const gives = field.type === 'formula' || field.type === 'rollup' ? field.gives : '';
  switch (field.type) {
    case 'number': case 'money': case 'percent': case 'progress': case 'rating': case 'counter': return 'number';
    case 'date': case 'made_at': case 'changed_at': return 'date';
    case 'status': case 'one_of': return 'choice';
    case 'several_of': return 'several';
    case 'person': case 'made_by': case 'changed_by': return 'person';
    case 'checkbox': return 'yes';
    case 'text': case 'long_text': case 'web': case 'email': case 'phone': return 'text';
    case 'formula': case 'rollup': return gives === 'number' ? 'number' : gives === 'date' || gives === 'time' ? 'date' : gives === 'yes' ? 'yes' : gives === 'text' ? 'text' : 'other';
    default: return 'other';
  }
}

/** Reads what a view has. Undefined for one that is more than a flat list. */
export function readFilters(kept: unknown): Filters | undefined {
  if (kept === null || kept === undefined) return { all: true, some: [] };
  const one = (it: unknown): it is OneFilter => typeof it === 'object' && it !== null && typeof (it as OneFilter).field === 'string' && typeof (it as OneFilter).is === 'string';
  if (one(kept)) return { all: true, some: [kept] };
  const { all, any } = kept as { all?: unknown; any?: unknown };
  const list = Array.isArray(all) ? all : Array.isArray(any) ? any : undefined;
  return list?.every(one) && !(all && any) ? { all: Array.isArray(all), some: list } : undefined;
}
/** Null for none, so the view forgets it. */
export const writeFilters = ({ all, some }: Filters): unknown => (some.length === 0 ? null : all ? { all: some } : { any: some });

const questionOf = (field: Field, is: string): Question | undefined => QUESTIONS[familyOf(field)].find((one) => one.is === is);
const listed = (value: Value): readonly string[] => (Array.isArray(value) ? value.map(String) : value === null || value === undefined ? [] : [String(value)]);

/** Whether a row is done. Every table with a status knows that, and there is no
 * column for it. */
export const DONE: Field = { id: 'done', name: 'Done', type: 'checkbox', options: [], many: false, time: false, range: false, currency: '', digits: undefined, max: 5, prefix: '', to: '', mirror: false, show: '', gives: '', error: undefined, main: false, note: '', removed: false };
/** The columns a filter can ask about. */
export const asksAbout = (fields: readonly Field[]): readonly Field[] => (fields.some((one) => one.type === 'status') ? [...fields, DONE] : fields);

/** `Due is before today`, `Status is one of Doing, Waiting`. */
export function sayFilter({ field: id, is, value }: OneFilter, fields: readonly Field[], person: (id: string) => string, day: (date: string) => string = (one) => one): string {
  if (id === DONE.id) return (is === 'is_not') === (value === true) ? 'Not done yet' : 'Done';
  const field = fields.find((one) => one.id === id);
  if (!field) return 'A column that is gone';
  if (familyOf(field) === 'yes') return `${field.name} is ${(is === 'is_not') === (value === true) ? 'off' : 'on'}`;
  const question = questionOf(field, is) ?? (['is', 'is_not', 'has', 'has_not'].includes(is) ? { is, name: is.replace('_', ' '), needs: 'choice' as const } : undefined);
  if (!question) return `${field.name} ${is.replaceAll('_', ' ')} ${listed(value).join(', ')}`.trim();
  const said = question.needs === 'nothing' ? '' : listed(value).map((one) => (one === 'me' ? 'me' : question.needs === 'period' ? (PERIODS[one]?.toLowerCase() ?? one) : ['choice', 'several'].includes(familyOf(field)) ? (choiceOf(field, one)?.name ?? one) : familyOf(field) === 'person' ? person(one) : question.needs === 'date' ? day(one) : one)).join(', ');
  return `${field.name} ${question.name}${said && ` ${said}`}`;
}

const at = (family: Family) => `is ${family}`;
/** One question, as a form: the column, what about it, and compared with what. */
export function askFilter(fields: readonly Field[], people: readonly string[]): Asked[] {
  const of = (values: Values) => fields.find((one) => one.id === values.field);
  const family = (values: Values) => { const field = of(values); return field && familyOf(field); };
  const needs = (values: Values): Needs | undefined => { const field = of(values); return field && questionOf(field, String(values[at(familyOf(field))] ?? ''))?.needs; };
  return [
    { id: 'field', name: 'Column', holds: { one_of: fields.map((one) => one.id) }, required: true, options: Object.fromEntries(fields.map((one) => [one.id, { name: one.name }])) },
    ...(Object.keys(QUESTIONS) as Family[]).map((one): Asked => ({
      id: at(one), name: 'Question', holds: { one_of: one === 'yes' ? ['on', 'off'] : QUESTIONS[one].map((each) => each.is) }, required: true, when: (values) => family(values) === one,
      options: one === 'yes' ? { on: { name: 'is on' }, off: { name: 'is off' } } : Object.fromEntries(QUESTIONS[one].map((each) => [each.is, { name: each.name }])),
    })),
    { id: 'text', name: 'Text', holds: 'text', required: true, when: (values) => needs(values) === 'text' },
    { id: 'number', name: 'Number', holds: 'number', required: true, when: (values) => needs(values) === 'number' },
    { id: 'date', name: 'Day', holds: 'text', required: true, example: 'today', help: 'Such as today, tomorrow, in 3 days or 24 Dec. Today is another day every day.', when: (values) => needs(values) === 'date' },
    { id: 'period', name: 'Time', holds: { one_of: Object.keys(PERIODS) }, required: true, options: Object.fromEntries(Object.entries(PERIODS).map(([id, name]) => [id, { name }])), when: (values) => needs(values) === 'period' },
    { id: 'me', name: 'Whoever is looking', holds: 'bool', when: (values) => needs(values) === 'person' },
    { id: 'people', name: 'People', holds: { many: 'user' }, people, when: (values) => needs(values) === 'person' },
    ...fields.filter((one) => one.options.length > 0).map((one): Asked => ({
      id: `choice ${one.id}`, name: 'Choices', holds: { many: { one_of: one.options.map((each) => each.id) } }, required: true, when: (values) => values.field === one.id && needs(values) === 'choice',
      options: Object.fromEntries(one.options.map((each) => [each.id, { name: each.name, ...(each.tint && { tint: each.tint }) }])),
    })),
  ];
}

/** What the form says, as a filter. Undefined if something is missing. */
export function filterFrom(values: Values, fields: readonly Field[]): OneFilter | undefined {
  const field = fields.find((one) => one.id === values.field);
  if (!field) return undefined;
  const family = familyOf(field);
  const is = String(values[at(family)] ?? '');
  if (family === 'yes') return is === '' ? undefined : { field: field.id, is: 'is', value: is === 'on' };
  const needs = questionOf(field, is)?.needs;
  if (!needs) return undefined;
  if (needs === 'nothing') return { field: field.id, is };
  const value = needs === 'choice' ? values[`choice ${field.id}`] : needs === 'person' ? [...(values.me === true ? ['me'] : []), ...listed(values.people)] : values[needs];
  return value === undefined || value === null || value === '' || (Array.isArray(value) && value.length === 0) ? undefined : { field: field.id, is, value };
}

/** The other way round, to change one. */
export function formOf({ field: id, is, value }: OneFilter, fields: readonly Field[]): Values {
  const field = fields.find((one) => one.id === id);
  if (!field) return {};
  const family = familyOf(field);
  if (family === 'yes') return { field: id, [at(family)]: (is === 'is_not') === (value === true) ? 'off' : 'on' };
  const needs = questionOf(field, is)?.needs;
  const some = listed(value);
  return {
    field: id, [at(family)]: is,
    ...(needs === 'choice' && { [`choice ${id}`]: some }), ...(needs === 'person' && { me: some.includes('me'), people: some.filter((one) => one !== 'me') }),
    ...((needs === 'text' || needs === 'number' || needs === 'date' || needs === 'period') && { [needs]: value as string | number }),
  };
}
