import { headOf, nameFor, titleOf } from '@node-black/app/names';
import type { Entry } from '@node-black/client';
import type { Words } from '@node-black/ui';
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { among, dayOfNote, dayTitle, fill, follows, groupOf, isTemplate, latestFirst, monthOf, noteOf, startOf } from '../src/about.ts';

const entry = (name: string, folder = 'notes', changed = 1000) => ({ ref: `node:${name}`, name, changed, above: [{ ref: `node:${folder}`, name: folder }] }) as unknown as Entry;

test('a title makes a file name that every system takes', () => {
  assert.deepEqual(['Winter storage', 'Lamps: which, where?', ' a/b\\c ', '...', '', 'CON', 'Größe 📏', 'a\nb'].map(nameFor),
    ['Winter storage.md', 'Lamps which, where.md', 'a b c.md', 'new note.md', 'new note.md', 'CON note.md', 'Größe 📏.md', 'a b.md']);
  assert.equal([...nameFor('📏'.repeat(200))].length, 83);
  // However somebody typed the letters, it is one name.
  assert.equal(nameFor('Gro\u0308\u00dfe'), nameFor('Gr\u00f6\u00dfe'));
  assert.deepEqual(['a.md', 'a.b.MD', 'plan.markdown', '.md', 'notes.txt'].map(titleOf), ['a', 'a.b', 'plan', '.md', 'notes.txt']);
});

test('the title in a text is its first line with words', () => {
  const plain = (line: string) => line.replace(/^#+ /, '');
  assert.equal(headOf('---\ntags: a\n---\n\n# Boats\n\nTwo.', plain), 'Boats');
  assert.equal(headOf('\n\n***\nJust words\nmore', plain), 'Just words');
  assert.equal(headOf('# \n', plain), '');
  assert.equal(headOf('', plain), '');
});

test('a file follows its title until it has a name of its own', () => {
  assert.ok(follows('Boats.md', 'Boats'));
  assert.ok(follows('Boats 2.md', 'Boats'), 'the name was taken');
  assert.ok(follows('Lamps which, where.md', 'Lamps: which, where?'));
  assert.ok(follows('new note.md', '') && follows('new note 7.md', 'Anything'));
  assert.ok(!follows('light.md', 'Boats'));
  assert.ok(!follows('Boats and rafts.md', 'Boats'));
  assert.ok(!follows('2026-12-24.md', 'Thursday 24 December'), 'a page of a journal keeps its day');
});

test('a day, a month, and what stands above a list', () => {
  assert.equal(dayTitle('2026-12-24'), 'Thursday 24 December');
  assert.deepEqual(['2026-12-24', '2026-12-25', '2026-12-23', '2026-12-18', '2026-12-17', '2025-12-24'].map((day) => groupOf(day, '2026-12-24')),
    ['Today', 'Today', 'Yesterday', 'Last seven days', 'December', 'December 2025']);
  assert.equal(monthOf('2026-02-01', '2026-12-24'), 'February');
  assert.deepEqual(['2026-12-24', '2026-12-24 2', '2026-12-240', 'december'].map((title) => dayOfNote({ title, folder: { ref: 'node:j', name: 'Journal' } })), ['2026-12-24', '2026-12-24', null, null]);
  assert.equal(dayOfNote({ title: '2026-12-24', folder: { ref: 'node:w', name: 'weekly' } }), null, 'the minutes of a meeting');
});

test('a template gets its day, and what it does not know stays', () => {
  const words = { date: () => '2026-12-24', clock: () => '09:30' } as unknown as Words;
  assert.equal(fill('# {{title}}, {{ Day }}\n{{date}} {{time}} {{weather}} {x}', { words, at: 0, title: 'Meeting' }), '# Meeting, Thursday 24 December\n2026-12-24 09:30 {{weather}} {x}');
  assert.equal(fill('{{title}}', { words, at: 0, title: '$& $1 {{day}}' }), '$& $1 {{day}}', 'a title is not a template');
});

test('a list without a connection finds words in the title and the beginning', () => {
  const all = [noteOf(entry('Winter storage.md', 'notes', 2), 'Winter storage Twelve boats fit'), noteOf(entry('Ropes.md', 'Templates', 3), 'The long ones')];
  assert.deepEqual(all.map((one) => [one.title, one.start, isTemplate(one)]), [['Winter storage', 'Twelve boats fit', false], ['Ropes', 'The long ones', true]]);
  assert.deepEqual(among(all, 'BOATS winter').map((one) => one.title), ['Winter storage']);
  assert.deepEqual(among(all, 'boats ropes'), []);
  assert.deepEqual([...all].sort(latestFirst).map((one) => one.title), ['Ropes', 'Winter storage']);
  assert.equal(startOf('Other   words', 'Title'), 'Other words');
  // A file with a name of its own takes nothing away from the title in the text.
  assert.equal(startOf('Varnish test Three coats', 'varnish'), 'Varnish test Three coats');
  assert.equal(startOf('Varnished Three coats', 'Varnish'), 'Varnished Three coats');
});
