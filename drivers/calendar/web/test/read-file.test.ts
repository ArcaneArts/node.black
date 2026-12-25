import assert from 'node:assert/strict';
import { test } from 'node:test';
import { toLocal, zoneClock } from '../src/days.ts';
import { eventsIn } from '../src/read-file.ts';

const zone = zoneClock('Europe/Amsterdam');
const file = (...events: string[]) => `BEGIN:VCALENDAR\r\nVERSION:2.0\r\n${events.map((one) => `BEGIN:VEVENT\r\n${one}\r\nEND:VEVENT\r\n`).join('')}END:VCALENDAR\r\n`;
const said = (text: string) => eventsIn(text, zone)?.map((one) => `${toLocal(one.from)} ${toLocal(one.to)} ${one.title}`);

test('every way a file says when something is', () => {
  assert.deepEqual(said(file(
    'SUMMARY:Far away\r\nDTSTART;TZID="America/New_York":20261224T090000\r\nDURATION:PT1H30M',
    'SUMMARY:Everywhere\r\nDTSTART:20261224T100000Z\r\nDTEND:20261224T110000Z',
    'SUMMARY:Holidays\r\nDTSTART;VALUE=DATE:20261225\r\nDTEND;VALUE=DATE:20261228',
    'SUMMARY:One day\r\nDTSTART;VALUE=DATE:20261231',
    'SUMMARY:Alarm clock\r\nDTSTART:20261224T070000',
  )), [
    '2026-12-24T07:00 2026-12-24T07:00 Alarm clock',
    '2026-12-24T11:00 2026-12-24T12:00 Everywhere',
    '2026-12-24T15:00 2026-12-24T16:30 Far away',
    '2026-12-25T00:00 2026-12-28T00:00 Holidays',
    '2026-12-31T00:00 2027-01-01T00:00 One day',
  ]);
});

test('folded lines, escaped text, alarms inside, and a changed time of a series', () => {
  const [one, ...others] = eventsIn(file(
    'SUMMARY:Lunch\\, then\r\n  a walk\r\nLOCATION:Pier 4\\nHarbor\r\nDTSTART:20261224T120000Z\r\nRRULE:FREQ=WEEKLY\r\nBEGIN:VALARM\r\nSUMMARY:Not this\r\nTRIGGER:-PT10M\r\nEND:VALARM',
    'SUMMARY:Later\r\nRECURRENCE-ID:20261231T120000Z\r\nDTSTART:20261231T130000Z',
  ), zone) ?? [];
  assert.deepEqual([one?.title, one?.place, one?.repeats, others.length], ['Lunch, then a walk', 'Pier 4 Harbor', true, 0]);
});

test('something else with the name of a calendar', () => {
  assert.equal(eventsIn('# Notes\n\nBEGIN:VCALENDAR is how a file starts.\n', zone), null);
  assert.equal(eventsIn('', zone), null);
  assert.deepEqual(eventsIn('BEGIN:VCALENDAR\nEND:VCALENDAR\n', zone), []);
  assert.deepEqual(eventsIn(file('SUMMARY:No time', 'SUMMARY:Nonsense\r\nDTSTART:soon'), zone), []);
});

test('a line made to keep the reader busy does not', () => {
  const started = performance.now();
  const bad = [`X;A=${'a,'.repeat(50_000)}"`, `X${';A=b'.repeat(50_000)}"`, `${'\n'.repeat(200_000)}x`, `DURATION:${'P1D'.repeat(50_000)}`];
  for (const line of bad) eventsIn(file(`SUMMARY:A\r\nDTSTART:20261224T120000Z\r\n${line}`), zone);
  eventsIn('\n'.repeat(500_000), zone);
  assert.ok(performance.now() - started < 3000, `${performance.now() - started} ms`);
});
