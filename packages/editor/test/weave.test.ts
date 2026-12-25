import assert from 'node:assert/strict';
import { test } from 'node:test';
import { weave } from '../src/weave.ts';

test('two people who change different lines both get their change', () => {
  const before = '# Boats\n\nTwo are free.\n\nAsk Lee.\n';
  assert.equal(weave(before, before.replace('Two', 'Three'), before.replace('Lee', 'Dana')), '# Boats\n\nThree are free.\n\nAsk Dana.\n');
  assert.equal(weave(before, `${before}Mine at the end.\n`, before.replace('# Boats', '# All boats')), '# All boats\n\nTwo are free.\n\nAsk Lee.\nMine at the end.\n');
  assert.equal(weave(before, before, 'something else'), 'something else');
  // The same line is for people to decide.
  assert.equal(weave(before, before.replace('Two', 'Three'), before.replace('free', 'taken')), null);
  assert.equal(weave(before, `${before}Mine.\n`, `${before}Theirs.\n`), null);
  assert.equal(weave(before, '', before.replace('Lee', 'Dana')), null);
});

test('no letter is lost, whatever two people change', () => {
  let seed = 7;
  const pick = (most: number) => (seed = (seed * 48271) % 2147483647) % most;
  const start = Array.from({ length: 30 }, (_, i) => `line ${i} é😀`);
  for (let round = 0; round < 400; round++) {
    const edit = (who: string) => {
      const all = [...start];
      for (let i = 0; i < 1 + pick(3); i++) all[pick(30)] += ` ${who}${i}`;
      return all;
    };
    const [mine, theirs] = [edit('m'), edit('t')];
    const both = weave(start.join('\n'), mine.join('\n'), theirs.join('\n'));
    const clash = start.some((one, i) => mine[i] !== one && theirs[i] !== one);
    if (clash) assert.equal(both, null);
    else assert.equal(both, start.map((one, i) => (mine[i] !== one ? mine[i] : theirs[i])).join('\n'));
  }
});
