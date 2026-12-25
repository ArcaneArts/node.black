// The fields of an event, for a new one and for one that is there.

import type { Field, Values } from '@node-black/ui';
import { TINTS } from '@node-black/ui';
import { DAY, partsOf, toDate, weekday, type ZoneClock } from './days.ts';
import type { Times } from './grid/drag.ts';

const WEEKDAYS = ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday', 'Sunday'];
const CODES = ['MO', 'TU', 'WE', 'TH', 'FR', 'SA', 'SU'];
const NTH = ['first', 'second', 'third', 'fourth', 'last'];

/** The ways an event repeats that people want most, for the day it is on. */
export function patterns(from: number): Record<string, { name: string; rule: string | null }> {
  const day = Math.floor(from / DAY);
  const { day: date } = partsOf(day);
  const on = weekday(day);
  const nth = Math.min(4, Math.floor((date - 1) / 7));
  return {
    never: { name: 'Never', rule: null },
    daily: { name: 'Every day', rule: 'FREQ=DAILY' },
    workdays: { name: 'Every weekday', rule: 'FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR' },
    weekly: { name: `Every ${WEEKDAYS[on]}`, rule: `FREQ=WEEKLY;BYDAY=${CODES[on]}` },
    two: { name: `Every other ${WEEKDAYS[on]}`, rule: `FREQ=WEEKLY;INTERVAL=2;BYDAY=${CODES[on]}` },
    monthly: { name: `Every month on the ${date}${date % 10 === 1 && date !== 11 ? 'st' : date % 10 === 2 && date !== 12 ? 'nd' : date % 10 === 3 && date !== 13 ? 'rd' : 'th'}`, rule: `FREQ=MONTHLY;BYMONTHDAY=${date}` },
    nth: { name: `Every month on the ${NTH[nth]} ${WEEKDAYS[on]}`, rule: `FREQ=MONTHLY;BYDAY=${nth === 4 ? -1 : nth + 1}${CODES[on]}` },
    yearly: { name: 'Every year', rule: 'FREQ=YEARLY' },
    other: { name: 'Another way', rule: null },
  };
}

export const REMINDERS: Record<string, { name: string; minutes: number[] | null }> = {
  usual: { name: 'As usual', minutes: null },
  none: { name: 'None', minutes: [] },
  now: { name: 'When it starts', minutes: [0] },
  five: { name: '5 minutes before', minutes: [5] },
  ten: { name: '10 minutes before', minutes: [10] },
  half: { name: '30 minutes before', minutes: [30] },
  hour: { name: '1 hour before', minutes: [60] },
  day: { name: '1 day before', minutes: [1440] },
};

/** `calendars` are the ones it can go in. Nothing to choose with only one. */
export function eventFields(times: Times, { calendars = [], people = [], fresh }: { calendars?: readonly { ref: string; name: string }[]; people?: readonly string[]; fresh: boolean }): Field[] {
  const days = (values: Values) => values.days === true;
  const more = (values: Values) => values.more === true;
  const repeats = patterns(times.from);
  const names = (all: Record<string, { name: string }>) => Object.fromEntries(Object.entries(all).map(([id, { name }]) => [id, { name }]));
  return [
    { id: 'title', name: 'Title', holds: 'text', required: true },
    { id: 'days', name: 'Whole day', holds: 'bool' },
    { id: 'start', name: 'Starts', holds: 'time', required: true, when: (v) => !days(v) },
    { id: 'end', name: 'Ends', holds: 'time', required: true, when: (v) => !days(v) },
    { id: 'first', name: 'First day', holds: 'date', required: true, when: days },
    { id: 'last', name: 'Last day', holds: 'date', required: true, when: days },
    { id: 'repeats', name: 'Repeats', holds: { one_of: Object.keys(repeats) }, required: true, options: names(repeats) },
    { id: 'rule', name: 'How', holds: 'text', required: true, example: 'every 2 weeks on Monday and Friday', when: (v) => v.repeats === 'other' },
    { id: 'place', name: 'Place', holds: 'text' },
    ...(fresh ? [
      { id: 'people', name: 'People', holds: { many: 'user' }, people } satisfies Field,
      { id: 'guests', name: 'Others, by mail', holds: { many: 'address' }, when: more } satisfies Field,
    ] : []),
    ...(calendars.length > 1 ? [{ id: 'calendar', name: 'Calendar', holds: { one_of: calendars.map((one) => one.ref) }, required: true, options: Object.fromEntries(calendars.map((one) => [one.ref, { name: one.name }])) } satisfies Field] : []),
    { id: 'more', name: 'More', holds: 'bool' },
    { id: 'notes', name: 'Notes', holds: 'text', long: true, when: more },
    { id: 'url', name: 'Web address', holds: 'text', when: more },
    { id: 'reminder', name: 'Remind me', holds: { one_of: Object.keys(REMINDERS) }, required: true, options: names(REMINDERS), when: more },
    { id: 'color', name: 'Color', holds: { one_of: [...TINTS] }, options: Object.fromEntries(TINTS.map((tint) => [tint, { name: tint[0]?.toUpperCase() + tint.slice(1), tint }])), when: more },
    { id: 'busy', name: 'Busy', holds: 'bool', when: more },
    { id: 'private', name: 'Private', holds: 'bool', help: 'Others see only that you are busy', when: more },
  ];
}

export const timesToValues = ({ from, to, days }: Times, zone: ZoneClock): Values => {
  const last = days ? Math.ceil(to / DAY) - 1 : Math.floor(to / DAY);
  // Going from days to hours starts in the morning.
  const morning = days ? Math.floor(from / DAY) * DAY + 9 * 3_600_000 : from;
  return {
    days, start: zone.toMoment(morning), end: zone.toMoment(days ? morning + 3_600_000 : to),
    first: toDate(Math.floor(from / DAY)), last: toDate(Math.max(last, Math.floor(from / DAY))),
  };
};

/** What was filled in, as an action takes it. Only what is different from
 * before, so nobody's change to something else is lost. */
export function toFields(values: Values, before: Values, times: Times): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  const other = (id: string) => values[id] !== before[id];
  const text = (id: string) => (typeof values[id] === 'string' && values[id].trim() !== '' ? values[id].trim() : null);
  for (const id of ['title', 'place', 'notes', 'url', 'color']) if (other(id)) out[id] = text(id);
  for (const id of ['busy', 'private']) if (other(id)) out[id] = values[id] === true;
  if (['days', 'start', 'end', 'first', 'last'].some(other)) {
    if (values.days === true) Object.assign(out, { start: values.first, end: values.last });
    else Object.assign(out, { start: new Date(Number(values.start)).toISOString(), end: new Date(Number(values.end)).toISOString() });
  }
  if (other('repeats') || values.repeats === 'other' && other('rule')) out.repeats = values.repeats === 'other' ? text('rule') : patterns(times.from)[String(values.repeats)]?.rule ?? null;
  const guests = [values.people, values.guests].flatMap((all) => (Array.isArray(all) ? all : []));
  if (guests.length > 0) out.guests = guests;
  return out;
}
