import type { Icon } from '@node-black/ui';
import { AlignLeft, Calendar, CalendarClock, CircleDot, Hash, ListChecks, Paperclip, TextCursorInput, ToggleLeft, Waypoints } from 'lucide-react';
import { type If, type Question, testsFor, type Type } from './model.ts';

export const TYPE: Readonly<Record<Type, { name: string; icon: Icon }>> = {
  text: { name: 'Text', icon: TextCursorInput },
  long_text: { name: 'Long text', icon: AlignLeft },
  number: { name: 'Number', icon: Hash },
  date: { name: 'Date', icon: Calendar },
  time: { name: 'Date and time', icon: CalendarClock },
  yes_no: { name: 'Yes or no', icon: ToggleLeft },
  one_of: { name: 'One of a list', icon: CircleDot },
  several_of: { name: 'Several of a list', icon: ListChecks },
  files: { name: 'Files', icon: Paperclip },
  node: { name: 'Something in here', icon: Waypoints },
};

/** `if Coming is yes`, for the line under a question. */
export function sayIf(when: If, all: readonly Question[], day: (at: number) => string): string {
  const of = all.find((one) => one.id === when.question);
  if (!of) return '';
  const test = testsFor(of).find((one) => one.is === when.is)?.name ?? '';
  const value = when.is === 'filled' || when.is === 'empty' ? '' : of.type === 'yes_no' ? (when.value === true ? 'yes' : 'no') : (of.options?.find((one) => one.id === when.value)?.name ?? (of.type === 'time' && typeof when.value === 'number' ? day(when.value) : String(when.value ?? '')));
  return `if “${of.label}” ${test}${value && ` ${value}`}`;
}
