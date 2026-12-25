// From what somebody typed to a new row: which columns quick entry knows, and
// what its marks mean in this table.

import type { Field, Value } from './model.ts';
import { type Known, type Mark, type Offer, type Quick, readQuick } from './quick.ts';

/** The date and the person that count, the way the driver picks them. */
export const mainOf = (fields: readonly Field[], type: 'date' | 'person'): Field | undefined =>
  fields.find((one) => one.type === type && one.main) ?? fields.find((one) => one.type === type);

const isPriority = (field: Field): boolean => /priority|urgency|importance/i.test(field.name) || field.id === 'priority';

export function knownIn(fields: readonly Field[], people: Known['people'], now: number): Known {
  const offers = (all: readonly Field[]): Offer[] => all.flatMap((field) => field.options.map((one) => ({ field: field.id, id: one.id, name: one.name })));
  const single = fields.filter((one) => one.type === 'one_of' || one.type === 'status');
  const date = mainOf(fields, 'date');
  return {
    now, people: mainOf(fields, 'person') ? people : [],
    choices: offers([...single.filter(isPriority), ...single.filter((one) => !isPriority(one))]),
    labels: offers(fields.filter((one) => one.type === 'several_of')),
    dates: date !== undefined, times: date?.time === true,
  };
}

/** A day as this column keeps it. Built from its parts, so it is that hour here
 * also when the clocks change. */
export function kept(field: Field, day: string, minutes = 0): string | number {
  const [y = 0, m = 1, d = 1] = day.split('-').map(Number);
  return field.time ? new Date(y, m - 1, d, 0, minutes).getTime() : day;
}

/** The day that was typed into a cell, if it is nothing but one day. It is worked
 * out here and not by the driver: "tomorrow" is what it is for whoever typed it,
 * wherever the server is. A range, or anything else, is left to the driver. */
export function dayIn(field: Field, text: string, now: number): { day: string; value: string | number } | undefined {
  const { title, marks: [mark] } = readQuick(text, { now, people: [], choices: [], labels: [], dates: true, times: field.time });
  return mark?.is === 'date' && title === '' ? { day: mark.day, value: kept(field, mark.day, mark.time) } : undefined;
}

/** The values a mark stands for. */
export function valuesOf({ title, marks }: Quick, fields: readonly Field[]): Record<string, Value> {
  const out: Record<string, Value> = { title };
  const add = (field: Field, id: string) => { out[field.id] = field.many || field.type === 'several_of' ? [...((out[field.id] as string[] | undefined) ?? []), id] : id; };
  for (const mark of marks) {
    if (mark.is === 'person') {
      const field = mainOf(fields, 'person');
      if (field) add(field, mark.id);
    } else if (mark.is === 'choice') {
      const field = fields.find((one) => one.id === mark.field);
      if (field) add(field, mark.id);
    } else {
      const field = mainOf(fields, 'date');
      if (field) out[field.id] = kept(field, mark.day, mark.time);
    }
  }
  return out;
}

/** What a mark says, for the line under the field. */
export function sayMark(mark: Mark, known: Known, day: (date: string) => string): string {
  if (mark.is === 'person') return known.people.find((one) => one.id === mark.id)?.name ?? '';
  if (mark.is === 'choice') return [...known.choices, ...known.labels].find((one) => one.field === mark.field && one.id === mark.id)?.name ?? '';
  const time = mark.time === undefined ? '' : ` ${Math.floor(mark.time / 60)}:${String(mark.time % 60).padStart(2, '0')}`;
  return `${day(mark.day)}${time}`;
}

/** The group a new row goes into when nobody says which: the first one that is
 * not done, or it would be finished before it was begun. */
export function groupFor(field: Field | undefined, groups: readonly { value: Value }[]): number {
  if (field?.type !== 'status') return 0;
  const at = groups.findIndex(({ value }) => { const choice = field.options.find((one) => one.id === value); return choice !== undefined && choice.group !== 'done'; });
  return Math.max(0, at);
}

/** What a new row in a group starts with: the status of its lane, the person of
 * its part of the list. Nothing where the driver works the group out. */
export function startsIn(field: Field | undefined, value: Value): Record<string, Value> {
  if (!field || value === null || value === undefined || !['status', 'one_of', 'several_of', 'person', 'checkbox', 'text', 'rating', 'number'].includes(field.type)) return {};
  return { [field.id]: field.many || field.type === 'several_of' ? (Array.isArray(value) ? value : [value]) : value };
}
