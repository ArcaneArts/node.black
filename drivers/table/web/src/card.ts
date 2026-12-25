// What a row says in little room: on a card, in a list, on a phone. The name,
// when it is due, who it is for, and the words people chose for it.

import type { Card, Tint, Words } from '@node-black/ui';
import { mainOf } from './adds.ts';
import { choiceOf } from './change.ts';
import type { Column, Field, Row, Value } from './model.ts';
import { listOf } from './say.ts';

export interface Small {
  id: string;
  name: string;
  /** When it is due, said the short way. */
  when: string | undefined;
  /** It should have been done by now. */
  late: boolean;
  who: readonly string[];
  tags: readonly { name: string; tint?: Tint }[];
  subtasks: string | undefined;
}

/** The last day or moment something is due: the end, if it has one. */
function dueOf(field: Field | undefined, row: Row): Value {
  return field && (row.values[`${field.id}__end`] ?? row.values[field.id]);
}

/** @param columns The columns of the view. What is hidden there is not on a card.
 * @param without A field everybody can see already, such as the one of the lane. */
export function smallOf(row: Row, columns: readonly Column[], words: Words, now: number, without?: string): Small {
  const fields = columns.map((one) => one.field).filter((one) => one.id !== without);
  const [date, person] = [mainOf(fields, 'date'), mainOf(fields, 'person')];
  const due = dueOf(date, row);
  const at = typeof due === 'number' ? due : typeof due === 'string' ? words.fromDate(due) : null;
  const day = at === null ? undefined : words.heading(at);
  const today = words.midnight(now);
  return {
    id: row.id,
    name: String(row.values.title ?? '') || 'No name',
    when: at === null ? (typeof due === 'string' ? due : undefined) : typeof due === 'number' ? `${day}, ${words.clock(at)}` : day,
    // A whole day is over when the next one begins.
    late: row.done !== true && at !== null && (typeof due === 'number' ? at < now : at < today),
    who: person ? listOf(row.values[person.id]) : [],
    tags: fields.filter((one) => one.type === 'one_of' || one.type === 'several_of').flatMap((field) => listOf(row.values[field.id]).map((id) => {
      const choice = choiceOf(field, id);
      return { name: choice?.name ?? id, ...(choice?.tint && { tint: choice.tint }) };
    })),
    subtasks: row.subtasks && row.subtasks.count > 0 ? `${row.subtasks.done} of ${row.subtasks.count}` : undefined,
  };
}

export function cardOf({ id, name, when, late, who, tags, subtasks }: Small): Card {
  const note = [when, subtasks].filter((one) => one !== undefined).join(', ');
  return { id, name, who, tags, ...(late ? { live: { tone: 'attention' as const, text: note } } : note && { note }) };
}
