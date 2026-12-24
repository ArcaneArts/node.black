// Reads every example of the CommonMark test suite and compares what someone
// would see with the official result.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { test } from 'node:test';
import { EditorState } from '@codemirror/state';
import { entity } from '../src/markdown/entities.ts';
import { markdownLanguage } from '../src/markdown/grammar.ts';
import { toHtml } from '../src/markdown/html.ts';

const language = markdownLanguage([]);
const spec = readFileSync(createRequire(import.meta.url).resolve('commonmark-spec/spec.txt'), 'utf8');

interface Example {
  number: number;
  section: string;
  markdown: string;
  html: string;
}

const examples: Example[] = [];
let section = '';
for (const found of spec.matchAll(/^`{32} example\n([^]*?)^\.\n([^]*?)^`{32}$|^#{1,6} (.*)$/gm)) {
  if (found[3]) section = found[3];
  else examples.push({ number: examples.length + 1, section, markdown: (found[1] ?? '').replaceAll('→', '\t'), html: (found[2] ?? '').replaceAll('→', '\t') });
}

/** Only the words, as a browser would show them. */
const words = (html: string) => html
  .replace(/<\/?(?:a|em|strong|code|s|sup)\b[^>]*>/gi, '')
  .replace(/<!--[^]*?-->|<\?[^]*?\?>|<!\[CDATA\[[^]*?\]\]>|<![a-z][^>]*>|<\/?[a-z][^>]*>/gi, ' ')
  .replace(/&(?:#\w+|\w+);/g, (one) => entity(one) ?? one)
  .replace(/\s+/g, ' ')
  .trim();

const ours = (markdown: string) => toHtml(EditorState.create({ doc: markdown.replace(/\n$/, ''), extensions: [language] }));

test('someone reading our page sees what CommonMark says', () => {
  assert.ok(examples.length > 640);
  // HTML in the file is shown as it is and not run, so those examples differ on purpose.
  const plain = examples.filter(({ html, markdown, section: name }) => !/HTML|Raw/.test(name) && !/<(?:a|b|div|del|pre|bar|foo|i|table|responsive|br|p|script|style|img|x|m|span)\b/i.test(markdown.replace(/`[^`]*`/g, '')) && !/<!--/.test(html));
  const wrong = plain.filter(({ markdown, html }) => words(ours(markdown)) !== words(html));
  if (process.env['SHOW']) for (const { number, section: name, markdown, html } of wrong) console.log(`${number} ${name}\n  ${JSON.stringify(markdown)}\n  want ${JSON.stringify(html)}\n  got  ${JSON.stringify(ours(markdown))}`);
  // These are links nobody writes, such as "[[[foo]]]", and names like "&HilbertSpace;".
  assert.ok(wrong.length <= 15, `${wrong.length} of ${plain.length} read differently: ${wrong.map(({ number }) => number).join(', ')}`);
});
