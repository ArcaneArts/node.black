import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { test } from 'node:test';
import { edit, format, join, linkTo, literal, read, shown, split, wrapFor, write } from '../src/markdown/inline.ts';
import { dice } from './dice.ts';

const none = () => false;
const type = (text: string, insert: string) => {
  const at = text.indexOf('|');
  const { text: out, cursor } = edit(text.replace('|', ''), { from: at, to: at, insert, typed: true }, none);
  return `${out.slice(0, cursor)}|${out.slice(cursor)}`;
};
const cut = (text: string) => {
  const from = text.indexOf('[[');
  const to = text.indexOf(']]') - 2;
  return edit(text.replace('[[', '').replace(']]', ''), { from, to, insert: '', typed: true }, none).text;
};
/** What someone sees, with the looks named. */
const looks = (text: string) => read(text, none).map((atom) => `${atom.show}${atom.wraps.map((wrap) => wrap.format).sort().join('')}`);

test('reading and writing changes nothing', () => {
  for (const text of ['a **b** c', '***a** b*', '**a *b***', '[**a**](/u "t")', '`` a`b ``', '**a**__b__', 'a\\*b &amp; c', '![x](y) [^1] [[Name]]', 'a  \nb\\\nc', '<kbd>x</kbd> <b>y</b>', '_a_b_', '**a `b` c**', '<https://a.b>', '*a **b** c*']) {
    assert.equal(write(read(text, none)).text, text);
  }
});

test('reading and writing every example in the CommonMark test suite changes nothing', () => {
  const spec = readFileSync(createRequire(import.meta.url).resolve('commonmark-spec/spec.txt'), 'utf8');
  const examples = [...spec.matchAll(/^`{32} example\n([^]*?)^\.\n/gm)].map((found) => (found[1] ?? '').replaceAll('→', '\t'));
  assert.ok(examples.length > 600);
  for (const example of examples) for (const paragraph of example.split(/\n\n+/)) assert.equal(write(read(paragraph, none)).text, paragraph);
});

test('marks are hidden and words are not', () => {
  assert.equal(shown(read('a **b** [c](d) `e` \\* &amp; <kbd>f</kbd>', none)), 'a b c e * & f');
  assert.equal(shown(read('one\ntwo', none)), 'one two');
  assert.equal(shown(read('see [this] and [that][x]', none)), 'see [this] and [that][x]');
  assert.equal(shown(read('see [this] and [that][x]', (label) => label === 'x' || label === 'this')), 'see this and that');
});

test('typing Markdown makes what it says', () => {
  assert.equal(type('**bold*|', '*'), '**bold**|');
  assert.equal(type('`code|', '`'), '`code`|');
  assert.equal(type('**bold**|', ' and'), '**bold** and|');
  assert.equal(type('2 | 3', '*'), '2 *| 3');
});

test('typing at the edge of bold never shows a star', () => {
  assert.equal(type('**bold|**', 'er'), '**bolder|**');
  assert.equal(type('**bold|**', ' '), '**bold** |');
  assert.equal(type('**|bold**', ' '), ' |**bold**');
  assert.equal(type('**bo|ld**', ' '), '**bo |ld**');
  assert.equal(type('_it|_', 's'), '_its|_');
  assert.equal(type('**a|**b', '!'), '**a**!|b');
});

test('a word after a space goes on being bold', () => {
  const space = edit('**bold**', { from: 6, to: 6, insert: ' ', typed: true }, none);
  assert.equal(space.text, '**bold** ');
  assert.ok(space.carry);
  const word = edit(space.text, { from: 9, to: 9, insert: 'w', typed: true, wraps: space.carry }, none);
  assert.equal(word.text, '**bold w**');
  assert.equal(word.cursor, 8);
});

test('deleting across marks keeps what is left as it was', () => {
  assert.equal(cut('a **b[[c** d]]e'), 'a **b**e');
  assert.equal(cut('a [[b **c]]d** e'), 'a **d** e');
  assert.equal(cut('**bold [[word]]**'), '**bold** ');
  assert.equal(cut('a **[[b]]** c'), 'a  c');
  assert.equal(cut('**a**[[ ]]**b**'), '**ab**');
  assert.equal(cut('_a_[[ ]]b'), '*a*b');
  assert.equal(cut('[te[[xt](/u) mo]]re'), '[te](/u)re');
  assert.equal(cut('`a[[` b]]c'), '`a`c');
  assert.equal(cut('a[[\\*]]b'), 'ab');
  assert.equal(cut('5 *[[ ]]3*'), '5 *3*');
});

test('looks can be added and removed', () => {
  const at = (text: string, name: 'strong' | 'em' | 'code', on: boolean) => {
    const from = text.indexOf('[[');
    const to = text.indexOf(']]') - 2;
    return format(text.replace('[[', '').replace(']]', ''), from, to, wrapFor(name), on, none).text;
  };
  assert.equal(at('a [[b]] c', 'strong', true), 'a **b** c');
  assert.equal(at('a[[ b ]]c', 'strong', true), 'a **b** c');
  assert.equal(at('**a [[b]] c**', 'strong', false), '**a** b **c**');
  assert.equal(at('[[**a**]]', 'strong', false), 'a');
  assert.equal(at('**a** [[b]]', 'em', true), '**a** *b*');
  assert.equal(at('[[a **b** c]]', 'em', true), '*a **b** c*');
  assert.equal(at('[[a *b]] c*', 'strong', true), '**a *b*** *c*');
  assert.equal(at('[[a*b]]', 'code', true), '`a*b`');
  assert.equal(at('[[a`b]]', 'code', true), '``a`b``');
  assert.equal(at('[[`a*b*`]]', 'code', false), 'a\\*b*');
  assert.equal(at('"[[Hi!]]"s', 'strong', true), '"**Hi!**"s');
  assert.equal(at('[[Hi!]]s', 'strong', true), '**Hi**!s');
  assert.equal(at('**a**[[b]]', 'strong', true), '**ab**');
});

test('links', () => {
  assert.equal(format('see this', 4, 8, linkTo('/a b'), true, none).text, 'see [this](</a b>)');
  assert.equal(format('see [this](/a)', 5, 9, linkTo(''), false, none).text, 'see this');
  assert.equal(type('[this|](/a)', '!'), '[this!|](/a)');
});

test('splitting and joining', () => {
  assert.deepEqual(split('a **bc** d', 5, none), ['a **b**', '**c** d']);
  assert.deepEqual(split('a **b c** d', 6, none), ['a **b** ', '**c** d']);
  assert.equal(join('**a**', '**b**', none).text, '**ab**');
  assert.equal(join('a', 'b', none).at, 1);
  assert.equal(join('*', 'a*', none).text, '\\*a*');
});

test('text that looks like Markdown can be kept as text', () => {
  for (const text of ['*a* _b_ `c`', '[a](b)', '<b>', 'a \\* b', '&amp;', '**', '[[x]]', '~~a~~', '2 * 3 * 4', 'snake_case_name']) assert.equal(shown(read(literal(text), none)), text);
  assert.equal(literal('2 * 3 * 4'), '2 * 3 * 4');
  assert.equal(literal('snake_case_name'), 'snake_case_name');
});

const WORDS = ['a', 'Bo', ' ', ' ', '. ', '"', 'é', '👍', '*', '_', '`', '**', '**b c**', '*d*', '_e f_', '`g*`', '~~h~~', '[i **j**](/k)', '![l](m)', '\\*', '&amp;', '<kbd>n</kbd>', '[^1]', '\n', '  \n', '[', ']', '<', '***o* p**', '(q)'];

test('ten thousand random deletions and letters do what they look like', () => {
  const roll = dice(7);
  let gaveUp = 0;
  for (let round = 0; round < 10_000; round++) {
    const flat = Array.from({ length: 1 + roll(9) }, () => WORDS[roll(WORDS.length)] ?? '').join('').trim();
    if (/\n\s*\n/.test(flat)) continue;
    const atoms = read(flat, none);
    if (atoms.length === 0) continue;
    const first = roll(atoms.length);
    const last = Math.min(atoms.length - 1, first + roll(4));
    const a = atoms[first];
    const b = atoms[last];
    if (!a || !b) continue;
    const insert = roll(2) === 0 ? '' : 'z';
    const { text } = edit(flat, { from: a.at, to: b.at + b.src.length, insert, typed: false }, none);
    const wanted = shown(atoms.slice(0, first)) + insert + shown(atoms.slice(last + 1));
    // Nobody sees how many spaces there are before a line break.
    const seen = (words: string) => words.replace(/\s+/g, ' ').trimEnd();
    assert.equal(seen(shown(read(text, none))), seen(wanted), `${JSON.stringify(flat)} without ${first} to ${last} became ${JSON.stringify(text)}`);
    // Every word keeps its look, unless Markdown has no way to say it.
    if (/ \n/.test(flat)) continue;
    const before = looks(flat);
    const after = looks(text);
    const same = [...before.slice(0, first), ...before.slice(last + 1)].every((look, i) => look === after[i < first ? i : i + insert.length] || /^[\s\p{P}\p{S}]/u.test(look));
    if (!same) gaveUp += 1;
  }
  assert.ok(gaveUp < 100, `${gaveUp} of 10000 lost a look on a letter`);
});
