// From what somebody typed to a new row: which columns quick entry knows, and
// what its marks mean in this table.

import type { Field, Value } from './model.ts';
import type { Known, Mark, Offer, Quick } from './quick.ts';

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
      if (!field) continue;
      // Built from its parts, so it is that hour here also when the clocks change.
      const [y = 0, m = 1, d = 1] = mark.day.split('-').map(Number);
      out[field.id] = field.time ? new Date(y, m - 1, d, 0, mark.time ?? 0).getTime() : mark.day;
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

/** What a new row in a group starts with: the status of its lane, the person of
 * its part of the list. Nothing where the driver works the group out. */
export function startsIn(field: Field | undefined, value: Value): Record<string, Value> {
  if (!field || value === null || value === undefined || !['status', 'one_of', 'several_of', 'person', 'checkbox', 'text', 'rating', 'number'].includes(field.type)) return {};
  return { [field.id]: field.many || field.type === 'several_of' ? (Array.isArray(value) ? value : [value]) : value };
}
