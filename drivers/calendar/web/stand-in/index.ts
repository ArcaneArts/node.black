// The calendar on the made-up server: believable events, and as much of the
// driver as the screens need. The real one is in Rust. Its manifest is here as
// `manifest.json`, and a test there says when that is out of date.

import type { Change, Manifest, NodeRecord } from '@node-black/client';
import { LONG, type PlayedDriver, Problem, type Seed, type World } from '@node-black/client/stand-in';
import { addMonths, DAY, type DayNumber, fromDate, HOUR, MINUTE, monthOf, partsOf, toDate, toLocal, weekday, weekOf } from '../src/days.ts';
import type { Seen } from '../src/events.ts';
import MANIFEST from './manifest.json' with { type: 'json' };

type Fields = Record<string, unknown>;

/** When a rule falls, for the few kinds of rule that the screens can make. */
export function falls(rule: string, start: DayNumber, from: DayNumber, to: DayNumber): DayNumber[] {
  const parts = Object.fromEntries(rule.split(';').map((part) => part.split('=') as [string, string]));
  const every = Number(parts.INTERVAL ?? 1);
  const codes = ['MO', 'TU', 'WE', 'TH', 'FR', 'SA', 'SU'];
  const on = parts.BYDAY?.split(',') ?? [];
  const until = parts.UNTIL ? fromDate(parts.UNTIL.replace(/^(\d{4})(\d{2})(\d{2}).*/, '$1-$2-$3')) : Infinity;
  let left = Number(parts.COUNT ?? Infinity);
  const out: DayNumber[] = [];
  for (let day = start; day <= Math.min(to, until) && left > 0; day += 1) {
    const date = partsOf(day);
    const first = partsOf(start);
    const picks = {
      DAILY: () => (day - start) % every === 0,
      WEEKLY: () => ((weekOf(day) - weekOf(start)) / 7) % every === 0 && (on.length > 0 ? on.includes(codes[weekday(day)] ?? '') : weekday(day) === weekday(start)),
      MONTHLY: () => ((date.year - first.year) * 12 + date.month - first.month) % every === 0 && (on[0] ? nth(day, on[0]) : date.day === Number(parts.BYMONTHDAY ?? first.day)),
      YEARLY: () => (date.year - first.year) % every === 0 && date.month === first.month && date.day === first.day,
    }[parts.FREQ as 'DAILY'];
    if (!picks?.()) continue;
    left -= 1;
    if (day >= from) out.push(day);
  }
  return out;
}
function nth(day: DayNumber, code: string): boolean {
  const [, count, name] = /^(-?\d+)(\w\w)$/.exec(code) ?? [];
  if (['MO', 'TU', 'WE', 'TH', 'FR', 'SA', 'SU'][weekday(day)] !== name) return false;
  return count === '-1' ? addMonths(monthOf(day), 1) - day <= 7 : Math.floor((partsOf(day).day - 1) / 7) + 1 === Number(count);
}

const ruleWords = (rule: string): string => {
  const days: Record<string, string> = { MO: 'Monday', TU: 'Tuesday', WE: 'Wednesday', TH: 'Thursday', FR: 'Friday', SA: 'Saturday', SU: 'Sunday' };
  const parts = Object.fromEntries(rule.split(';').map((part) => part.split('=') as [string, string]));
  if (parts.BYDAY === 'MO,TU,WE,TH,FR') return 'Every weekday';
  const unit = { DAILY: 'day', WEEKLY: 'week', MONTHLY: 'month', YEARLY: 'year' }[parts.FREQ ?? ''] ?? 'week';
  const on = parts.BYDAY?.split(',').map((code) => days[code.slice(-2)]).join(' and ');
  return `Every ${parts.INTERVAL ? `${parts.INTERVAL} ${unit}s` : unit}${on ? ` on ${on}` : ''}`;
};

const dayOf = (at: unknown): DayNumber => (typeof at === 'number' ? Math.floor(at / DAY) : fromDate(String(at)));
const shifted = (at: unknown, days: number): number | string => (typeof at === 'number' ? at + days * DAY : toDate(fromDate(String(at)) + days));
const of = (records: readonly NodeRecord[], kind: string) => records.filter((one) => one.kind === kind);

/** Every time of every event between two days. */
function seen(records: readonly NodeRecord[], me: string, from: DayNumber, to: DayNumber): Seen[] {
  const changes = new Map(of(records, 'change').map((one) => [`${String(one.fields.series)}_${String(one.fields.key)}`, one.fields]));
  const said = new Map(of(records, 'answer').filter((one) => one.fields.user === me).map((one) => [`${String(one.fields.event)}${one.fields.key ? `_${String(one.fields.key)}` : ''}`, one.fields.answer]));
  return of(records, 'event').flatMap((record): Seen[] => {
    const { fields: own, id } = record;
    const first = dayOf(own.start);
    const long = dayOf(own.end) - first;
    const rule = typeof own.repeats === 'string' ? own.repeats : null;
    const days = rule ? falls(rule, first, from - long - 40, to + 40) : [first];
    return days.flatMap((day): Seen[] => {
      const key = rule ? toDate(day).replaceAll('-', '') : undefined;
      const change = key ? changes.get(`${id}_${key}`) : undefined;
      if (change?.gone) return [];
      const fields: Fields = { ...own, start: shifted(own.start, day - first), end: shifted(own.end, day - first), ...change };
      if (dayOf(fields.start) > to || dayOf(fields.end) < from) return [];
      const secret = own.private === true && own.by !== me;
      const answer = (key && said.get(`${id}_${key}`)) ?? said.get(id);
      return [{
        ...Object.fromEntries(['start', 'end', 'color', 'status', 'private', 'by', ...(secret ? [] : ['place', 'url'])].filter((name) => fields[name] !== undefined).map((name) => [name, fields[name]])),
        id, ...(key && { key, repeats: true }), ...(change && { changed: true }), title: secret ? 'Busy' : String(fields.title), busy: fields.busy !== false,
        ...(own.invited === true && { invited: true }), ...(answer !== undefined && { answer }),
      } as Seen];
    });
  }).sort((a, b) => dayOf(a.start) - dayOf(b.start));
}

/** Only sentences such as "Lunch with Dana friday 12:30 at the harbor". */
function understand(text: string, now: number): { title: string; start: number; end: number; place?: string; people: { text: string; user: string | null }[]; guests: string[]; parts: { what: string; text: string; from: number; to: number }[] } {
  const parts: { what: string; text: string; from: number; to: number }[] = [];
  let title = text;
  const take = (what: string, pattern: RegExp): RegExpExecArray | null => {
    const found = pattern.exec(text);
    if (!found) return null;
    parts.push({ what, text: found[0], from: found.index, to: found.index + found[0].length });
    title = title.replace(found[0], '');
    return found;
  };
  const names = ['monday', 'tuesday', 'wednesday', 'thursday', 'friday', 'saturday', 'sunday'];
  const today = Math.floor(now / DAY);
  const on = take('day', /\b(today|tomorrow|monday|tuesday|wednesday|thursday|friday|saturday|sunday)\b/i)?.[1]?.toLowerCase();
  const time = take('time', /\b(\d{1,2}):(\d{2})\b/);
  const place = take('place', /\bat ([a-z][\w' ]+)$/i)?.[1];
  const day = on === undefined || on === 'today' ? today : on === 'tomorrow' ? today + 1 : today + ((names.indexOf(on) - weekday(today) + 7) % 7 || 7);
  const start = day * DAY + (time ? Number(time[1]) * HOUR + Number(time[2]) * MINUTE : 11 * HOUR);
  const people = [...text.matchAll(/\bwith ([A-Z]\w+)/g)].map((one) => ({ text: one[1] ?? '', user: (one[1] ?? '').toLowerCase() }));
  title = title.replace(/\s+/g, ' ').trim();
  return { title: title === '' ? 'New event' : title[0]?.toUpperCase() + title.slice(1), start, end: start + HOUR, ...(place && { place: place[0]?.toUpperCase() + place.slice(1) }), people, guests: [], parts: parts.sort((a, b) => a.from - b.from) };
}

const moment = (text: unknown): number | string => {
  // `tomorrow 15:00` is for `quick_add`. The real one refuses it here too.
  if (!/^\d{4}-\d{2}-\d{2}(T\d{2}:\d{2}.*)?$/.test(String(text))) throw new Problem({ error: 'bad_input', field: 'start', why: `"${String(text)}" is not a day such as 2026-12-24 or a time such as 2026-12-24T09:30` });
  return typeof text === 'string' && text.length > 10 ? Date.parse(/[Z+]/.test(text.slice(10)) ? text : `${text}Z`) : String(text);
};

export const calendarDriver: PlayedDriver = {
  manifest: MANIFEST as unknown as Manifest,
  act({ action, on, input }, { me, now, records, newId }) {
    const mine = of(records, 'mine').find((one) => one.id === me)?.fields ?? {};
    const window = (): [DayNumber, DayNumber] => [dayOf(String(input.from).slice(0, 10)), dayOf(String(input.to).slice(0, 10)) - 1];
    const put = (kind: string, id: string, fields: Fields): Change => ({ put: { kind, id, fields } }) as Change;
    const patch = (kind: string, id: string, fields: Fields): Change => ({ patch: { kind, id, fields } }) as Change;
    const times = (from: Fields): Fields => ({ ...(from.start !== undefined && { start: moment(from.start) }), ...(from.end !== undefined && { end: moment(from.end) }) });
    switch (action) {
      case 'look': {
        const [from, to] = window();
        return { reply: { events: seen(records, me, from, to), more: false, ...mine } };
      }
      case 'open': {
        if (!on) return {};
        const key = String(input.key ?? '');
        const day = key ? fromDate(key.replace(/(\d{4})(\d{2})(\d{2})/, '$1-$2-$3')) : dayOf(on.fields.start);
        const one = seen(records, me, day - 40, day + 40).find((it) => it.id === on.id && (key === '' || it.key === key)) ?? {};
        const answers = new Map(of(records, 'answer').filter((it) => it.fields.event === on.id).map((it) => [it.fields.user, it.fields.answer]));
        const guests = of(records, 'guest').filter((it) => it.fields.event === on.id).map((it) => ({ ...it.fields, answer: answers.get(it.fields.user) ?? it.fields.answer }));
        const rule = on.fields.repeats;
        return { reply: { ...one, notes: on.fields.notes, ...(typeof rule === 'string' && { rule, rule_words: ruleWords(rule) }), guests } };
      }
      case 'busy': {
        const [from, to] = window();
        return { reply: { busy: seen(records, me, from, to).filter((it) => it.busy && typeof it.start === 'number').map((it) => [it.start, it.end]) } };
      }
      case 'find_time': {
        const [from] = window();
        const long = Number(input.minutes) * MINUTE;
        const people = [['', seen(records, me, from, from + 14).filter((it) => it.busy && typeof it.start === 'number').map((it) => [it.start, it.end])], ...Object.entries((input.busy ?? {}) as Fields)] as [string, [number, number][]][];
        const all: { start: number; end: number; from: string; to: string; missing: string[] }[] = [];
        for (let day = from; day < from + 14; day += 1) {
          if (weekday(day) >= 5) continue;
          for (let at = 9 * HOUR; at + long <= 17 * HOUR; at += 30 * MINUTE) {
            const start = day * DAY + at;
            if (start < now) continue;
            const missing = people.filter(([, times]) => times.some(([a, b]) => a < start + long && b > start)).map(([name]) => name);
            all.push({ start, end: start + long, from: toLocal(start), to: toLocal(start + long), missing });
          }
        }
        const best = all.sort((a, b) => a.missing.length - b.missing.length || a.start - b.start);
        const out: typeof all = [];
        for (const one of best) if (out.length < Number(input.limit ?? 10) && out.every((it) => Math.abs(it.start - one.start) >= long)) out.push(one);
        return { reply: { times: out } };
      }
      case 'understand':
        return { reply: understand(String(input.text), now) };
      case 'quick_add': {
        const found = understand(String(input.text), now);
        const id = newId();
        const fields = { title: found.title, start: found.start, end: found.end, busy: true, by: me, ...(found.place && { place: found.place }) };
        return { changes: [put('event', id, fields)], said: 'added {title}', values: fields, reply: { id, understood: found } };
      }
      case 'add': {
        const id = newId();
        const { guests, before: _, zone: _zone, ...rest } = input;
        const fields: Fields = { busy: true, by: me, ...Object.fromEntries(Object.entries(rest).filter(([, value]) => value !== null)), ...times(input) };
        const asked = (Array.isArray(guests) ? guests : []).map((who, i) => put('guest', `${id}_${i}`, String(who).includes('@') ? { event: id, email: String(who).replace(/.*<|>.*/g, '') } : { event: id, user: who }));
        return { changes: [put('event', id, fields), ...asked], said: 'added {title}', values: fields, reply: { id } };
      }
      case 'change':
      case 'move':
      case 'remove': {
        if (!on) return {};
        const { key, which, zone: _, ...rest } = input;
        const one = on.fields.repeats !== undefined && which !== 'all' && which !== 'later' && key !== undefined;
        const said = { change: 'changed {title}', move: 'moved {title}', remove: 'removed {title}' }[action];
        if (one) {
          const id = `${on.id}_${String(key)}`;
          const was = of(records, 'change').find((it) => it.id === id)?.fields ?? {};
          return { changes: [put('change', id, { ...was, series: on.id, key, ...(action === 'remove' ? { gone: true } : { ...rest, ...times(rest) }) })], said, values: on.fields };
        }
        if (which === 'later' && key !== undefined) {
          // The old one ends the day before, and a new one goes on from there.
          const day = fromDate(String(key).replace(/(\d{4})(\d{2})(\d{2})/, '$1-$2-$3'));
          const cut = `${String(on.fields.repeats).replace(/;?(UNTIL|COUNT)=[^;]*/g, '')};UNTIL=${toDate(day - 1).replaceAll('-', '')}`;
          const by = day - dayOf(on.fields.start);
          const next = { ...on.fields, start: shifted(on.fields.start, by), end: shifted(on.fields.end, by), ...rest, ...times(rest) };
          return { changes: [patch('event', on.id, { repeats: cut }), ...(action === 'remove' ? [] : [put('event', `${on.id}_from_${String(key)}`, next)])], said, values: on.fields };
        }
        if (action === 'remove') return { changes: [{ remove: { kind: 'event', id: on.id } } as Change], said, values: on.fields };
        const to = times(rest);
        if (typeof key === 'string' && to.start !== undefined) {
          const by = dayOf(on.fields.start) - fromDate(key.replace(/(\d{4})(\d{2})(\d{2})/, '$1-$2-$3'));
          Object.assign(to, { start: shifted(to.start, by), end: shifted(to.end, by) });
        }
        return { changes: [patch('event', on.id, { ...rest, ...to })], said, values: on.fields };
      }
      case 'invite':
      case 'uninvite': {
        if (!on) return {};
        const asked = (Array.isArray(input.guests) ? input.guests : []).map((who) => String(who).replace(/.*<|>.*/g, ''));
        const there = of(records, 'guest').filter((it) => it.fields.event === on.id);
        if (action === 'uninvite') return { changes: there.filter((it) => asked.includes(String(it.fields.user ?? it.fields.email))).map((it) => ({ remove: { kind: 'guest', id: it.id } }) as Change), said: 'took somebody off {title}', values: on.fields };
        const away = asked.filter((who) => who.includes('@'));
        const letter = away.length > 0 ? [put('letter', `${on.id}_request`, { to: away, method: 'request', title: `Invitation: ${String(on.fields.title)}`, file: `invite-${on.id}`, event: on.id, made: now, by: me })] : [];
        return { changes: [...letter, ...asked.map((who) => put('guest', `${on.id}_${newId()}`, { event: on.id, ...(who.includes('@') ? { email: who } : { user: who }), ...(input.optional === true && { optional: true }) }))], said: 'invited somebody to {title}', values: on.fields };
      }
      case 'receive': {
        // What was uploaded came with a notice: here an answer to our own call,
        // elsewhere an invitation. The file in the tree is the harbor's.
        const call = of(records, 'event').find((one) => one.id === 'call');
        if (!String(input.file).startsWith('node:') && call) return { changes: [put('guest', 'call_lee', { event: 'call', user: 'lee' }), put('answer', 'call_lee', { event: 'call', user: 'lee', answer: 'yes' })], reply: { ids: ['call'], count: 1, left_out: [] } };
        if (!String(input.file).startsWith('node:')) return { changes: [put('event', 'party', { title: 'Harbor party', start: Date.UTC(2026, 11, 31, 20), end: Date.UTC(2026, 11, 31, 23), place: 'Pier 4', busy: true, by: 'dana', uid: 'party.danas@nbk', organizer_user: 'dana', invited: true })], said: 'added {title}', values: { title: 'Harbor party' }, reply: { ids: ['party'], count: 1, left_out: [] } };
        const race = newId();
        return { changes: [put('event', race, { title: 'Evening race', start: Date.UTC(2027, 4, 5, 17), end: Date.UTC(2027, 4, 5, 19, 30), busy: true, by: me })], said: 'added {title}', values: { title: 'Evening race' }, reply: { ids: [race], count: 3, left_out: [] } };
      }
      case 'envelope':
        return on ? { reply: { to: on.fields.to, subject: on.fields.title, text: String(on.fields.title), file: 'BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nEND:VCALENDAR\r\n' } } : {};
      case 'sent':
        return on ? { changes: [{ remove: { kind: 'letter', id: on.id } } as Change] } : {};
      case 'answer':
        if (!on) return {};
        return { changes: [put('answer', `${on.id}_${input.key ? `${String(input.key)}_` : ''}${me}`, { event: on.id, user: me, answer: input.answer, ...(input.key !== undefined && { key: input.key }) })], said: 'said {answer} to {title}', values: { ...on.fields, answer: input.answer } };
      case 'look_like':
        return { changes: [put('mine', me, { ...mine, ...input })] };
      case 'remind':
        return on ? { changes: [put('reminder', on.id, input)] } : {};
      default:
        return {};
    }
  },
};

const record = (kind: string, id: string, fields: Fields): NodeRecord => ({ kind, id, fields }) as NodeRecord;

const HARBOR_DAYS = `BEGIN:VCALENDAR
VERSION:2.0
PRODID:-//Harbor//Days//EN
BEGIN:VEVENT
UID:1@harbor.example
SUMMARY:Open day
LOCATION:The harbor
DTSTART;VALUE=DATE:20270515
DTEND;VALUE=DATE:20270517
END:VEVENT
BEGIN:VEVENT
UID:2@harbor.example
SUMMARY:Boats go into the water
LOCATION:Pier 4
DTSTART;TZID=Europe/Amsterdam:20270403T100000
DTEND;TZID=Europe/Amsterdam:20270403T130000
END:VEVENT
BEGIN:VEVENT
UID:3@harbor.example
SUMMARY:Evening race
DTSTART;TZID=Europe/Amsterdam:20270505T190000
DTEND;TZID=Europe/Amsterdam:20270505T213000
RRULE:FREQ=WEEKLY;COUNT=16
END:VEVENT
END:VCALENDAR
`;

const POST = (method: string, uid: string, more: string) => `BEGIN:VCALENDAR
VERSION:2.0
METHOD:${method}
BEGIN:VEVENT
UID:${uid}
DTSTAMP:20261224T090000Z
${more}
END:VEVENT
END:VCALENDAR
`;

/** Adds believable calendars to a made-up organization. With `many`, one of them
 * has that many events in a year. With `invited`, notices came with files. */
export function withCalendars(world: World, { now, many = 0, invited = false }: { now: number; many?: number; invited?: boolean }): World {
  const today = Math.floor(now / DAY);
  const monday = weekOf(today);
  const at = (day: number, hour: number, minutes = 0) => (monday + day) * DAY + hour * HOUR + minutes * MINUTE;
  const event = (id: string, title: string, start: number | string, long: number | string, more: Fields = {}) => record('event', id, { title, start, end: typeof start === 'number' ? start + Number(long) * MINUTE : long, busy: typeof start === 'number', by: 'dana', ...more });
  const day = (by: number) => toDate(monday + by);
  const launch = [
    event('standup', 'Standup', at(-21, 9, 15), 15, { repeats: 'FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR', place: 'Harbor office' }),
    event('call', 'Launch call', at(3, 15), 30, { url: 'https://meet.example.com/launch', notes: 'Go through **the list** once more.\n\n- Weather messages\n- The booking page' }),
    event('water', 'Try it on the water', at(7, 9), 180, { place: 'Pier 4', invited: true }),
    event('design', 'Design review', at(1, 13), 60, { by: 'lee' }),
    event('copy', 'Read the texts', at(1, 13, 30), 45, { status: 'maybe' }),
    event('open', 'We open', day(24), day(24), { color: 'red' }),
    event('demo', 'Demo for the harbor', at(2, 11), 90, { place: 'Town hall' }),
    event('retro', 'Look back', at(4, 16), 60, { status: 'cancelled' }),
    record('guest', 'water_0', { event: 'water', user: 'sam' }), record('guest', 'water_1', { event: 'water', user: 'lee' }),
    record('guest', 'water_2', { event: 'water', email: 'mika@example.org', name: 'Mika Holm', answer: 'yes' }),
    record('answer', 'water_lee', { event: 'water', user: 'lee', answer: 'maybe' }),
  ];
  const home = [
    event('lunch', 'Lunch with Dana', at(3, 12, 30), 60, { by: 'sam', place: 'The harbor' }),
    event('swim', 'Swim', at(-20, 7), 45, { by: 'sam', repeats: 'FREQ=WEEKLY;BYDAY=TU,TH', busy: false }),
    event('dentist', 'Dentist', at(8, 10, 30), 30, { by: 'sam', private: true }),
    event('holiday', 'Holidays', day(4), day(6), { by: 'sam' }),
    event('birthday', 'Birthday of Lee', '2020-12-29', '2020-12-29', { by: 'sam', repeats: 'FREQ=YEARLY' }),
    event('late', 'Night train', at(5, 22), 540, { by: 'sam' }),
  ];
  const boats = [
    event('trip', 'Boats in the yard', day(0), day(9)),
    event('check', 'Check the engines', at(2, 10), 120, { place: 'Boathouse' }),
    event('paint', 'Paint', at(9, 9), 480),
    event('long', LONG, at(16, 10), 90, { place: LONG }),
  ];
  const rooms = Array.from({ length: many }, (_, i) => event(`m${i}`, `Meeting ${i + 1}`, (today - 180 + (i % 365)) * DAY + (7 + (i * 7) % 12) * HOUR + (i % 4) * 15 * MINUTE, 30 + (i % 4) * 15));
  const node = (id: string, name: string, parent: string, by: string, records: NodeRecord[]): Seed => ({ id, name, kind: 'calendar', parent, by, at: now - HOUR, records });
  return {
    ...world,
    drivers: [...world.drivers.filter((one) => one.manifest.id !== 'calendar'), calendarDriver],
    ...(invited && { notices: [
      { to: 'sam', what: 'driver', kind: 'calendar', id: 'invited', who: 'dana', at: now - 5 * MINUTE, said: 'invited you to Harbor party', file: POST('REQUEST', 'party.danas@nbk', 'SUMMARY:Harbor party\nLOCATION:Pier 4\nDTSTART:20261231T200000Z\nDTEND:20261231T230000Z\nORGANIZER;X-NBK-USER=dana:urn:nbk:user:dana') },
      { to: 'sam', what: 'driver', kind: 'calendar', id: 'answered', who: 'lee', at: now - 9 * MINUTE, said: 'said yes to Launch call', file: POST('REPLY', 'call.launch@nbk', 'SUMMARY:Launch call\nDTSTART:20261224T150000Z\nATTENDEE;X-NBK-USER=lee;PARTSTAT=ACCEPTED:urn:nbk:user:lee') },
      // This one is in a calendar that Sam can open.
      { to: 'sam', what: 'driver', kind: 'calendar', id: 'invited', who: 'lee', at: now - 12 * MINUTE, said: 'invited you to Check the engines', file: POST('REQUEST', 'check.boats@nbk', 'SUMMARY:Check the engines\nDTSTART:20261223T100000Z\nDTEND:20261223T120000Z\nORGANIZER;X-NBK-USER=lee:urn:nbk:user:lee') },
      ...(world.notices ?? []),
    ] as World['notices'] }),
    nodes: [
      ...world.nodes.filter((one) => one.id !== 'launch'),
      node('launch', 'launch', 'api', 'dana', launch), node('home', 'home', 'sam', 'sam', home), node('boats', 'boats', 'boathouse', 'lee', boats),
      // A file from somebody else, which stays a file.
      { id: 'harbor-days', name: 'harbor days.ics', kind: 'file', parent: 'journal', by: 'sam', at: now - HOUR, versions: [{ by: 'sam', at: now - HOUR, said: 'added it', text: HARBOR_DAYS }] },
      ...(many > 0 ? [node('rooms', 'rooms', 'api', 'dana', rooms)] : []),
    ],
  };
}

