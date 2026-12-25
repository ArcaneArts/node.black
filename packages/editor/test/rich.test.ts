import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { align, apply, change, dress, EMPTY, typed } from '../src/rich/edit.ts';
import { read, THING } from '../src/rich/read.ts';
import { disturb } from './rich.ts';

/** As Word writes it, with much left out. */
const WORD = String.raw`{\rtf1\ansi\deff0{\fonttbl{\f0\froman\fcharset0 Times;}{\f3\fnil\fcharset204 Arial;}}{\colortbl;\red255\green0\blue0;}{\stylesheet{\ql Normal;}{\s1\ql\b heading 1;}}{\*\generator Word}
{\header Page 1\par}\pard\plain\s1\qc\b\fs32 The \u252?roof\b0\par
\pard\plain First {\footnote\pard\plain A note.}{\*\shppict{\pict\pngblip 89504e47}}{\nonshppict{\pict\bin4 {}}\ }}then \cf1 red\cf0 .\par
\trowd\cellx100\cellx200\pard\intbl What\cell Euro\cell\row\trowd\pard\intbl Sails\cell 12\cell\row
\pard {\f3 \'cf\'f0\'e8\'e2\'e5\'f2}\line again\par
{\pard \li360 \fi-360 {\listtext\tab 1.\tab}One\par}{\pard {\listtext\tab 2.\tab}\b\i Two\par}}`;
const MAC = readFileSync(new URL('./rich/textedit.rtf', import.meta.url), 'latin1');
const PAD = '{\\rtf1\\ansi\\ansicpg932\\deff0\\nouicompat{\\fonttbl{\\f0\\fnil\\fcharset128 Yu Gothic;}{\\f1\\fnil\\fcharset0 Calibri;}}\r\n{\\*\\generator Riched20 10.0.19041}\\viewkind4\\uc1 \r\n\\pard\\sa200\\sl276\\slmult1\\f0\\fs22\\lang17 \\\'83\\\'70\\\'83\\\'93\\f1  and \\ul bread\\ulnone\\par\r\n\\b\\f0\\\'8c\\\'8e\\b0\\f1\\par\r\n}\r\n\0';

test('it sees what people see', () => {
  const word = read(WORD);
  assert.equal(word.text, `The \u00fcroof\nFirst ${THING}then red.\nWhat${THING}Euro${THING}\nSails${THING}12${THING}\n\u041f\u0440\u0438\u0432\u0435\u0442\u2028again\n${THING}One\n${THING}Two\n`);
  assert.deepEqual([...word.things.values()].map(({ is, shown }) => [is, shown]), [['picture', ''], ['cell', ''], ['cell', ''], ['row', ''], ['cell', ''], ['cell', ''], ['row', ''], ['dot', '1.'], ['dot', '2.']]);
  const look = (at: number) => word.looks[word.look[at] ?? 0];
  assert.deepEqual([look(0)?.bold, look(0)?.size, look(word.text.indexOf('red'))?.color, look(word.text.indexOf('Two'))?.italic], [true, 32, '#ff0000', true]);
  assert.equal(word.lines[0]?.align, 'center');
  assert.equal(read(PAD).text, '\u30d1\u30f3 and bread\n\u6708\n');
  assert.equal(read(EMPTY).text, '');
});

test('an edit is as small as it can be', () => {
  const rich = read(MAC);
  const at = rich.text.indexOf('bold') + 4;
  assert.equal(apply(MAC, change(rich, [{ from: at, to: at, insert: 'er \u20ac' }])), MAC.replace('\\b bold\n', '\\b bolder \\u8364?\n'));
  const it = rich.text.indexOf('it ');
  assert.equal(apply(MAC, dress(rich, it, it + 2, { bold: true })), MAC.replace('\\i it\n', '\\i {\\b it}\n'));
  // On and off again does not pile up.
  const twice = read(apply(MAC, dress(rich, it, it + 2, { bold: true })));
  assert.equal(apply(twice.source, dress(twice, it, it + 2, { bold: false })), MAC.replace('\\i it\n', '\\i {\\b0 it}\n'));
  assert.deepEqual(change(rich, []), []);
  assert.equal(align(rich, 0, 0, 'left'), MAC);
});

test('a letter never becomes a part of a word of the file', () => {
  const open = read("{\\rtf1 a\\b\\'e9 b\\b0\\par c}");
  assert.equal(open.text, 'a\u00e9 b\nc');
  for (const [edit, text] of [[{ from: 1, to: 2, insert: '' }, 'a b\nc'], [{ from: 1, to: 2, insert: 'x' }, 'ax b\nc'], [{ from: 1, to: 3, insert: '' }, 'ab\nc'], [{ from: 4, to: 4, insert: '-1' }, 'a\u00e9 b-1\nc']] as const) {
    assert.equal(read(apply(open.source, change(open, [edit]))).text, text);
  }
});

test('a list goes on with its dot, or the next number', () => {
  const rich = read(WORD);
  const at = rich.text.indexOf('Two') + 3;
  const more = read(apply(WORD, change(rich, [{ from: at, to: at, insert: typed(rich, at, '\n') }])));
  assert.deepEqual([...more.things.values()].filter(({ is }) => is === 'dot').map(({ shown }) => shown), ['1.', '2.', '3.']);
});

test('what makes no sense does not stop it', () => {
  for (const odd of ['', '{\\rtf1', '{\\rtf1 {{{', '{\\rtf1 }}}} a', "{\\rtf1 \\'zz\\'8", '{\\rtf1 \\', '{\\rtf1 \\bin99999 a', '{\\rtf1 \\u55357 x\\u-99999 y}', '{\\rtf1 {\\field{\\*\\fldinst HYPERLINK "x}{\\fldrslt y}}']) {
    const rich = read(odd);
    assert.ok(rich.end <= odd.length && rich.from.every((from, at) => from <= (rich.to[at] ?? 0) && (rich.to[at] ?? 0) <= odd.length), odd);
  }
});

for (const [name, file] of Object.entries({ word: WORD, mac: MAC, wordpad: PAD, empty: EMPTY })) {
  test(`a thousand edits at random, in a file from ${name}`, () => {
    for (let seed = 1; seed <= 25; seed++) disturb(file, seed, 40);
  });
}
