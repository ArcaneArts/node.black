import assert from 'node:assert/strict';
import { afterEach, beforeEach, mock, test } from 'node:test';
import { Problem, type ProgramHears } from '../../client/src/wire.ts';
import { Session } from '../src/session.ts';

interface Line { ask: any; hears: ProgramHears; notes: any[]; sent: string; closed: boolean }

let lines: Line[] = [];
let screen = '';
let prints: (() => void)[] = [];
const open = (ask: unknown, hears: ProgramHears) => {
  const line: Line = { ask, hears, notes: [], sent: '', closed: false };
  lines.push(line);
  return {
    send: (bytes: Uint8Array) => { line.sent += new TextDecoder().decode(bytes); },
    note: (note: unknown) => { line.notes.push(note); },
    end: () => {},
    close: () => { line.closed = true; },
    waiting: () => 0,
  };
};
const shows = {
  print: (bytes: Uint8Array, done: () => void) => { screen += new TextDecoder().decode(bytes); prints.push(done); },
  clear: (first: string) => { screen = first; },
  size: () => ({ rows: 10, cols: 40 }),
};
const drawn = () => { for (const done of prints.splice(0)) done(); };
const last = () => lines.at(-1)!;
const bytes = (text: string) => new TextEncoder().encode(text);
const seen = (line: Line) => line.notes.filter((note) => 'seen' in note).map((note) => note.seen);
const unavailable = new Problem({ error: 'unavailable', what: 'this computer' } as never);

let time = 0;
function begin(id?: string): Session {
  const it = new Session({ open, id, now: () => time });
  it.show(shows);
  return it;
}
const wait = (ms: number) => { time += ms; mock.timers.tick(ms); };

beforeEach(() => { [lines, screen, prints, time] = [[], '', [], 0]; mock.timers.enable({ apis: ['setTimeout', 'setInterval', 'Date'] }); });
afterEach(() => mock.timers.reset());

test('it opens a shell, prints, and says what is on the screen', () => {
  const it = begin();
  assert.deepEqual(last().ask, { shell: { size: { rows: 10, cols: 40 } } });
  // Somebody types before it is there.
  it.type('cd ');
  last().hears.open({ open: { id: 'a1', quiet: 0 } }, 'use');
  assert.equal(it.phase.at, 'open');
  last().hears.bytes(bytes('hello'));
  assert.equal(screen, 'hello');
  // Only once it is drawn, or a slow phone would be sent more and more.
  assert.deepEqual(seen(last()), []);
  drawn();
  assert.deepEqual(seen(last()), [5]);
  it.type('ls\r');
  assert.equal(last().sent, 'cd ls\r');
  last().hears.note({ over: { code: 3, why: null } });
  assert.deepEqual(it.phase, { at: 'over', code: 3, why: null });
  assert.deepEqual(last().notes.at(-1), { known: {} });
  assert.ok(last().closed);
});

test('it goes back to the same one after a break, and gets only what is missing', () => {
  const it = begin();
  last().hears.open({ open: { id: 'a1', quiet: 0 } }, '');
  last().hears.bytes(bytes('hello'));
  drawn();
  const old = last();
  old.hears.over({});
  assert.equal(it.phase.at, 'lost');
  assert.equal(it.type('rm'), false);
  wait(300);
  assert.deepEqual(last().ask, { again: { id: 'a1', size: { rows: 10, cols: 40 }, have: 5 } });
  // The computer is not there yet, and it waits longer each time.
  last().hears.over({ problem: unavailable });
  wait(599);
  assert.equal(lines.length, 2);
  wait(1);
  assert.equal(lines.length, 3);
  last().hears.open({ open: { id: 'a1', quiet: 5 } }, '');
  assert.equal(it.replays, false);
  // Something late from the first connection is not printed twice.
  old.hears.bytes(bytes('late'));
  last().hears.bytes(bytes(' again'));
  assert.equal(screen, 'hello again');
  assert.equal(last().sent, '');
});

test('what was answered before is not answered again', () => {
  const it = begin('a1');
  assert.deepEqual(last().ask, { again: { id: 'a1', size: { rows: 10, cols: 40 } } });
  last().hears.open({ open: { id: 'a1', quiet: 104 } }, '');
  last().hears.note({ jump: { from: 100, first: '<modes>' } });
  last().hears.bytes(bytes('what'));
  assert.equal(screen, '<modes>what');
  // This is where the terminal would type the answer to a question.
  assert.equal(it.type('\u001b[1;1R'), false);
  assert.equal(last().sent, '');
  drawn();
  assert.equal(it.type('x'), true);
  assert.deepEqual(seen(last()), [104]);
});

test('it says why it is over, and does not come back then', () => {
  const it = begin();
  last().hears.open({ open: { id: 'a1', quiet: 0 } }, '');
  last().hears.over({ why: 'access was taken away' });
  // It could have been the computer that lost its line.
  assert.equal(it.phase.at, 'lost');
  wait(300);
  last().hears.over({ problem: new Problem({ error: 'refused', why: 'this terminal is not there any more' } as never) });
  assert.deepEqual(it.phase, { at: 'ended', why: 'access was taken away' });
  wait(60_000);
  assert.equal(lines.length, 2);
});

test('it notices that nobody answers', () => {
  const it = begin();
  last().hears.open({ open: { id: 'a1', quiet: 0 } }, '');
  const echo = () => last().notes.filter((note) => 'echo' in note).at(-1).echo;
  time += 48;
  last().hears.note({ echo: echo() });
  assert.equal(it.delay, 48);
  for (let i = 0; i < 3; i += 1) wait(5_000);
  assert.equal(it.phase.at, 'lost');
  assert.ok(lines[0]!.closed);
  wait(300);
  last().hears.open({ open: { id: 'a1', quiet: 0 } }, '');
  // A phone that was in a pocket does not wait that long.
  it.wake();
  wait(3_000);
  assert.equal(it.phase.at, 'lost');
});

test('another device takes it, and it can be taken back', () => {
  const it = begin();
  last().hears.open({ open: { id: 'a1', quiet: 0 } }, '');
  last().hears.note({ taken: {} });
  assert.equal(it.phase.at, 'taken');
  wait(60_000);
  assert.equal(lines.length, 1);
  it.take();
  assert.equal(last().ask.again.id, 'a1');
  it.leave();
  assert.ok(last().closed);
});
