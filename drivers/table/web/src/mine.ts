// What is mine to do, across every table. Each table calls its columns
// something else, so each is asked in its own words.

import type { Words } from '@node-black/ui';
import { mainOf } from './adds.ts';
import { type Small, smallOf } from './card.ts';
import type { Field, Looked, Row } from './model.ts';

/** What to ask a table for my open tasks. Undefined for one where nothing is
 * ever done, or nobody is ever responsible. */
export function askMine(fields: readonly Field[]): Record<string, unknown> | undefined {
  const [person, status, date] = [mainOf(fields, 'person'), fields.find((one) => one.type === 'status'), mainOf(fields, 'date')];
  if (!person || !status) return undefined;
  return {
    filter: { all: [{ field: person.id, is: 'any_of', value: ['me'] }, { field: 'done', is: 'is', value: false }] },
    ...(date && { sort: [{ field: date.id }] }), limit: 100,
  };
}

export type When = 'late' | 'today' | 'soon' | 'later' | 'open';
export interface Mine {
  id: string;
  /** The table it is in, and the row there. */
  table: string;
  row: Row;
  name: string;
  small: Small;
  when: When;
  at: number | null;
}
export const WHENS: Readonly<Record<When, string>> = { late: 'Late', today: 'Today', soon: 'In the next seven days', later: 'Later', open: 'Without a day' };

/** My tasks of one table. */
export function mineIn(table: string, looked: Looked, fields: readonly Field[], words: Words, now: number): Mine[] {
  const [date, today] = [mainOf(fields, 'date'), words.midnight(now)];
  const columns = fields.map((field) => ({ field, width: 0 }));
  return (looked.rows ?? []).map((row): Mine => {
    const small = smallOf(row, columns, words, now);
    const due = date && (row.values[`${date.id}__end`] ?? row.values[date.id]);
    const at = typeof due === 'number' ? due : typeof due === 'string' ? words.fromDate(due) : null;
    // Counted in days of the calendar, because one of them may be an hour short.
    const days = at === null ? 0 : Math.round((words.midnight(at) - today) / 86_400_000);
    return { id: `${table} ${row.id}`, table, row, name: small.name, small, at, when: at === null ? 'open' : small.late ? 'late' : days === 0 ? 'today' : days <= 7 ? 'soon' : 'later' };
  });
}

/** All of them, by when they are due, each part in its order. */
export function sorted(all: readonly Mine[]): { when: When; tasks: Mine[] }[] {
  return (Object.keys(WHENS) as When[]).map((when) => ({ when, tasks: all.filter((one) => one.when === when).toSorted((a, b) => (a.at ?? 0) - (b.at ?? 0) || a.name.localeCompare(b.name)) })).filter((one) => one.tasks.length > 0);
}
