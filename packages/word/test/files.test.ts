import assert from 'node:assert/strict';
import { test } from 'node:test';
import { readOoxmlPackage, writeOoxmlPackage } from '@docx-editor.dev/core/store';
import { Original } from '../src/keep/keep.ts';
import { unpack } from '../src/keep/zip.ts';
import { ALL } from './all.ts';

/** Opened and written again by the editor, with nothing changed. */
function written(bytes: Uint8Array): Uint8Array {
  const read = readOoxmlPackage(bytes);
  assert.ok(read.ok, `it does not open: ${JSON.stringify(read)}`);
  return writeOoxmlPackage(read.package);
}

test('there are at least twenty files to try', () => assert.ok(ALL.size >= 20, String(ALL.size)));

for (const [name, bytes] of ALL) test(`${name}: writing it again loses nothing, and every byte comes back`, () => {
  const original = new Original(bytes);
  const again = written(bytes);
  assert.deepEqual(original.losses(again), []);
  const mended = unpack(original.mend(again));
  assert.deepEqual([...mended.keys()], [...original.parts.keys()]);
  for (const [part, was] of original.parts) assert.ok(Buffer.from(was).equals(Buffer.from(mended.get(part) ?? [])), `${part} is not the same`);
});
