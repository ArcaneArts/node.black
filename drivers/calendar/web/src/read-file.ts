// Just enough of a calendar file to show what is in it. Taking it in is up to
// the driver, which reads all of it.

import { DAY, fromDate, isZone, type ZoneClock, zoneClock } from './days.ts';
import type { Times } from './grid/drag.ts';

export interface InFile extends Times {
  title: string;
  place: string;
  repeats: boolean;
  off: boolean;
}

interface Property {
  name: string;
  params: ReadonlyMap<string, string>;
  value: string;
}

const unescape = (text: string): string => text.replace(/\\([\\;,nN])/g, (_, one: string) => (one === 'n' || one === 'N' ? ' ' : one)).trim();

/** `DTSTART;TZID="Europe/Amsterdam":20261224T150000`. A name or a value in
 * quotes may have a colon in it. */
function property(line: string): Property | null {
  const found = /^([\w-]+)((?:;[\w-]+=(?:"[^"]*"|[^",:;]*)(?:,(?:"[^"]*"|[^",:;]*))*)*):(.*)$/s.exec(line);
  if (!found) return null;
  const params = [...(found[2] ?? '').matchAll(/;([\w-]+)=("[^"]*"|[^;]*)/g)].map((one) => [(one[1] ?? '').toUpperCase(), (one[2] ?? '').replaceAll('"', '')] as const);
  return { name: (found[1] ?? '').toUpperCase(), params: new Map(params), value: found[3] ?? '' };
}

/** A time on the clock of whoever looks. A zone that nobody knows here counts
 * as their own. */
function clock({ value, params }: Property, zone: ZoneClock): { at: number; days: boolean } | null {
  const found = /^(\d{4})(\d{2})(\d{2})(?:T(\d{2})(\d{2})(\d{2})?(Z)?)?$/.exec(value.trim());
  if (!found) return null;
  const [, year, month, day, hour, minute, , utc] = found;
  const start = fromDate(`${year}-${month}-${day}`) * DAY;
  if (Number.isNaN(start)) return null;
  if (hour === undefined) return { at: start, days: true };
  const said = start + Number(hour) * 3_600_000 + Number(minute) * 60_000;
  const there = params.get('TZID') ?? '';
  return { at: utc ? zone.toClock(said) : there !== '' && isZone(there) ? zone.toClock(zoneClock(there).toMoment(said)) : said, days: false };
}

/** `PT1H30M` in milliseconds. */
function length(text: string): number {
  const found = /^\+?P(?:(\d+)W)?(?:(\d+)D)?(?:T(?:(\d+)H)?(?:(\d+)M)?(?:(\d+)S)?)?$/.exec(text.trim());
  const [weeks = 0, days = 0, hours = 0, minutes = 0, seconds = 0] = (found ?? []).slice(1).map((one) => Number(one ?? 0));
  return (((weeks * 7 + days) * 24 + hours) * 60 + minutes) * 60_000 + seconds * 1000;
}

/** The events in a file, the first one first. `null` if it is not a calendar. */
export function eventsIn(text: string, zone: ZoneClock): InFile[] | null {
  if (!/^\uFEFF?[ \t]*BEGIN:V(CALENDAR|EVENT)[ \t\r]*$/im.test(text)) return null;
  const events: InFile[] = [];
  const inside: string[] = [];
  let own = new Map<string, Property>();
  for (const line of text.replace(/\r\n?/g, '\n').replace(/\n[ \t]/g, '').split('\n')) {
    const one = property(line.replace(/^\uFEFF/, ''));
    if (!one) continue;
    if (one.name === 'BEGIN') {
      inside.push(one.value.trim().toUpperCase());
      if (inside.at(-1) === 'VEVENT') own = new Map();
    } else if (one.name === 'END') {
      if (inside.pop() !== 'VEVENT') continue;
      const get = (name: string) => unescape(own.get(name)?.value ?? '');
      const start = own.get('DTSTART');
      const from = start && clock(start, zone);
      // One changed time of a series is not another event.
      if (!from || own.has('RECURRENCE-ID')) continue;
      const end = own.get('DTEND');
      const last = end && clock(end, zone);
      const to = last ? last.at : from.at + (own.has('DURATION') ? length(get('DURATION')) : from.days ? DAY : 0);
      events.push({ title: get('SUMMARY') || 'No title', place: get('LOCATION'), from: from.at, to: Math.max(to, from.at + (from.days ? DAY : 0)), days: from.days, repeats: own.has('RRULE'), off: get('STATUS').toUpperCase() === 'CANCELLED' });
    } else if (inside.at(-1) === 'VEVENT' && !own.has(one.name)) own.set(one.name, one);
  }
  return events.sort((a, b) => a.from - b.from);
}
