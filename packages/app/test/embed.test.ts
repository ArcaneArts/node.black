import assert from 'node:assert/strict';
import { test } from 'node:test';
import { load } from './load.ts';

const { readEmbed, readLines, underHeading, withoutTop } = await load<typeof import('../src/embed/address.ts')>('/src/embed/address.ts');

test('an address says which node, what in it, and which part', () => {
  assert.deepEqual(readEmbed('node:k29x'), { ref: 'node:k29x', path: undefined, part: undefined });
  assert.deepEqual(readEmbed('node:k29x#view/board'), { ref: 'node:k29x', path: undefined, part: { type: 'view', id: 'board' } });
  assert.deepEqual(readEmbed('node:c0de/main/src/holds.rs#lines/10-24'), { ref: 'node:c0de', path: 'main/src/holds.rs', part: { type: 'lines', id: '10-24' } });
  assert.deepEqual(readEmbed('node:k29x/a%20b/c%23d.md#heading/What%20it%20is'), { ref: 'node:k29x', path: 'a b/c#d.md', part: { type: 'heading', id: 'What it is' } });
  // A heading may have a slash in it, and a word alone is a heading.
  assert.deepEqual(readEmbed('node:k29x#heading/In/out').part, { type: 'heading', id: 'In/out' });
  assert.deepEqual(readEmbed('node:k29x#costs').part, { type: 'heading', id: 'costs' });
});

test('an address that somebody typed wrong is no reason to fail', () => {
  for (const wrong of ['node:', 'node:#', 'node:k#', 'node:k#/', 'node:k#view/', 'node:k/%E0%A4%A#x/%', '#', '', 'node:k#//']) assert.doesNotThrow(() => readEmbed(wrong), wrong);
  assert.equal(readEmbed('node:k#').part, undefined);
  assert.equal(readEmbed('node:k#view/').part, undefined);
  assert.equal(readEmbed('node:k/').path, undefined);
});

test('lines are counted from 1, with both ends', () => {
  assert.deepEqual(readLines('10-24'), { from: 10, to: 24 });
  assert.deepEqual(readLines('24-10'), { from: 10, to: 24 });
  assert.deepEqual(readLines('L7'), { from: 7, to: 7 });
  assert.deepEqual(readLines('L3-L5'), { from: 3, to: 5 });
  for (const wrong of ['0', '0-4', '', 'x', '1-', '-3', '1-2-3', '99999999']) assert.equal(readLines(wrong), null, wrong);
});

const NOTE = `---
tags: a
---
# The Plover

First words.

## What it is

A boat.

### Small

Very.

\`\`\`sh
## What it costs
\`\`\`

## What it **costs** ##

A lot.

# After
`;
test('a heading ends at the next one that is as large', () => {
  assert.equal(underHeading(NOTE, 'What it is')?.text, 'A boat.\n\n### Small\n\nVery.\n\n```sh\n## What it costs\n```');
  assert.equal(underHeading(NOTE, 'small')?.text, 'Very.\n\n```sh\n## What it costs\n```');
  // Not the line in the code, and not minding how it is written.
  assert.deepEqual(underHeading(NOTE, 'what it costs'), { name: 'What it **costs**', text: 'A lot.' });
  assert.equal(underHeading(NOTE, 'what-it-is')?.name, 'What it is');
  assert.equal(underHeading(NOTE, 'After')?.text, '');
  assert.equal(underHeading(NOTE, 'Gone'), null);
  assert.ok(withoutTop(NOTE).startsWith('# The Plover'));
});
