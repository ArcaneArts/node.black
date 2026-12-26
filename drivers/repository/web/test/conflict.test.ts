import assert from 'node:assert/strict';
import { test } from 'node:test';
import { answersFor, both, type Chosen, type Conflict, isDone, keysOf, nameKeyOf, type Part, pathOfKey, placesOf, resultOf, saysOf, wholeKeyOf } from '../src/conflict.ts';

const choice = (ours: string, theirs: string, base = ''): Part => ({ choice: { base, ours, theirs } });
const file = (path: string, id: string, kind = 'file') => ({ path, id, kind });
const text = (parts: Part[], paths = ['a.md']): Conflict => ({ paths, kind: 'contents', why: '', base: null, ours: file(paths[0] ?? '', 'x'), theirs: file(paths.at(-1) ?? '', 'y'), parts });
/** Answers in the order of the questions. */
const picks = (one: Conflict, ...all: (Chosen | null)[]) => new Map(keysOf(one).flatMap((key, i): [string, Chosen][] => { const pick = all[i]; return pick ? [[key, pick]] : []; }));

test('a text is put together from what stays in each place', () => {
  const one = text([{ settled: 'a\n' }, choice('1\n', '2\n'), { settled: 'b\n' }, choice('', '3\n'), { settled: 'c' }]);
  assert.equal(resultOf(one, new Map(), null), null);
  assert.equal(resultOf(one, picks(one, 'into'), null), null, 'one is open');
  assert.equal(resultOf(one, picks(one, 'into', 'from'), null), 'a\n1\nb\n3\nc');
  assert.equal(resultOf(one, picks(one, 'both', 'into'), null), 'a\n1\n2\nb\nc');
  assert.equal(resultOf(one, picks(one, null, 'into'), 'from'), 'a\n2\nb\nc', 'the rest');
  // Own words without an end do not swallow the next line.
  assert.equal(resultOf(one, picks(one, { own: 'mine' }, { own: '' }), null), 'a\nmine\nb\nc');
});

test('lines end the way they do in the file', () => {
  assert.equal(both('ours', 'theirs'), 'ours\ntheirs');
  assert.equal(both('ours', 'theirs\r\n'), 'ours\r\ntheirs\r\n');
  assert.equal(both('', 'theirs'), 'theirs');
  assert.equal(both('ours', ''), 'ours');
  const last = text([{ settled: 'a\n' }, choice('ours', 'theirs')]);
  assert.equal(resultOf(last, picks(last, { own: 'mine' }), null), 'a\nmine', 'no end is added to the last line');
  const windows = text([choice('1\r\n', '2\r\n'), { settled: 'b\r\n' }]);
  assert.equal(resultOf(windows, picks(windows, { own: 'mine' }), null), 'mine\r\nb\r\n');
});

test('what was chosen belongs to the place, wherever that is by now', () => {
  const [before, after] = [text([choice('1\n', '2\n'), { settled: 'b\n' }, choice('3\n', '4\n')]), text([{ settled: 'new\n' }, choice('3\n', '4\n'), { settled: 'b\n' }, choice('1\n', '5\n')])];
  const chosen = picks(before, 'into', 'from');
  assert.deepEqual(placesOf(after).map((place) => chosen.get(place.key)), ['from', undefined]);
  // Two places with the same words are two questions.
  const twice = text([choice('1\n', '2\n'), { settled: 'b\n' }, choice('1\n', '2\n')]);
  assert.equal(new Set(keysOf(twice)).size, 2);
  assert.equal(pathOfKey(keysOf(twice)[0] ?? ''), 'a.md');
});

test('the lines around a place are the nearest three', () => {
  const [place] = placesOf(text([{ settled: '1\n2\n3\n4\n' }, choice('x\n', 'y\n'), { settled: '5\n6\n7\n8\n' }]));
  assert.deepEqual([place?.before, place?.after], ['2\n3\n4\n', '5\n6\n7\n']);
});

test('what is sent: a side where one side stays, and else the whole text', () => {
  const one = text([choice('1\n', '2\n'), { settled: 'b\n' }, choice('3\n', '4\n')]);
  assert.deepEqual(answersFor(one, new Map(), null), [], 'nothing was chosen');
  assert.deepEqual(answersFor(one, new Map(), 'into'), [], 'it is one of the rest');
  assert.deepEqual(answersFor(one, picks(one, 'into'), null), [], 'one is open');
  assert.deepEqual(answersFor(one, picks(one, 'into', 'into'), null), [{ path: 'a.md', take: 'into' }]);
  assert.deepEqual(answersFor(one, picks(one, 'from'), 'into'), [{ path: 'a.md', text: '2\nb\n3\n' }]);
  assert.deepEqual(answersFor(one, picks(one, { own: 'x\n' }, 'from'), null), [{ path: 'a.md', text: 'x\nb\n4\n' }]);
});

test('a file with two new names has a question about its name', () => {
  const moved: Conflict = { ...text([choice('1\n', '2\n')], ['old.md', 'a.md', 'b.md']), ours: file('a.md', 'x'), theirs: file('b.md', 'y') };
  const name = nameKeyOf(moved) ?? '';
  const [place = ''] = placesOf(moved).map((one) => one.key);
  assert.equal(isDone(moved, new Map([[place, 'into']]), null), false);
  assert.deepEqual(answersFor(moved, new Map([[name, 'into'], [place, 'into']]), null), [{ path: 'old.md', take: 'into' }]);
  assert.deepEqual(answersFor(moved, new Map([[name, 'into'], [place, 'from']]), null), [{ path: 'old.md', gone: true }, { path: 'a.md', text: '2\n' }, { path: 'b.md', gone: true }]);
});

test('a file that is gone on one side, or is no text, stays or goes as a whole', () => {
  const gone: Conflict = { ...text([]), parts: null, ours: null };
  assert.deepEqual(saysOf(gone, 'main', 'signs'), { why: 'main removed it, and signs changed it.', options: [{ id: 'from', name: 'Keep the file' }, { id: 'into', name: 'Remove it' }] });
  assert.deepEqual(answersFor(gone, new Map([[wholeKeyOf(gone) ?? '', 'into']]), null), [{ path: 'a.md', take: 'into' }]);
  const folder: Conflict = { ...gone, paths: ['a.md~4f', 'a.md'], theirs: file('a.md~4f', 'y') };
  assert.match(saysOf(folder, 'main', 'signs').why, /^On main there is a folder with this name\. .* a\.md~4f /);
  const moved: Conflict = { ...gone, paths: ['new.md', 'a.md'], theirs: file('new.md', 'y') };
  assert.match(saysOf(moved, 'main', 'signs').why, /^main removed it\. On signs it is called new\.md now\.$/);
  const kinds: Conflict = { ...gone, ours: file('a.md', 'x', 'link'), theirs: file('a.md', 'y') };
  assert.equal(saysOf(kinds, 'main', 'signs').why, 'It is a link on main and a file on signs.');
  // A program and a file are the same kind of thing for people.
  assert.match(saysOf({ ...kinds, ours: file('a.md', 'x', 'program') }, 'main', 'signs').why, /^Both changed it, /);
});
