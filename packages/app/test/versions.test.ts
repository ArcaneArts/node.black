import type { Happened } from '@node-black/client';
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { versionAt, versionsOf } from '../src/text/versions.ts';

const MINUTE = 60_000;
const change = (rev: number, who: string, at: number, what: Happened['what'] = 'contents'): Happened => ({ change: rev, ref: 'node:a', name: 'a', who: { user: { id: who, name: who, avatar: false }, through: null, really: null }, at, what, rev, said: [], can_undo: false });

test('one sitting is one version, and somebody else starts a new one', () => {
  const happened = [change(1, 'sam', 0, 'made'), change(2, 'sam', MINUTE), change(3, 'sam', 5 * MINUTE), change(4, 'lee', 6 * MINUTE), change(5, 'sam', 7 * MINUTE), change(7, 'sam', 60 * MINUTE), { ...change(8, 'sam', 61 * MINUTE, 'place'), rev: null }].toReversed();
  const versions = versionsOf(happened, () => 'changed it');
  assert.deepEqual(versions.map((one) => one.rev), [1, 3, 4, 5, 7]);
  // A comment on a revision in between belongs to the sitting it was part of.
  assert.equal(versionAt(versions, 3), 1);
  assert.equal(versionAt(versions, 6), 3);
  assert.equal(versionAt(versions, 99), 4);
});
