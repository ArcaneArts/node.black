import assert from 'node:assert/strict';
import { test } from 'node:test';
import { imagesAs, imagesIn, inOrder, jobOf, runOf, stepsIn, took } from '../src/runs-model.ts';

const sign = (said: object) => `##[nbk]${JSON.stringify(said)}\n`;

test('what a job printed is taken apart into its steps', () => {
  const { before, steps } = stepsIn([
    '##[group]Getting alpine ready\n', '##[endgroup]\n',
    sign({ step: 0, name: 'Build', at: 1000 }), 'one\n', '##[error]It broke\n', sign({ step: 0, end: 'failure', at: 3000 }),
    // The one in between was left out, and says nothing.
    sign({ step: 2, name: 'Tell', at: 3000 }), 'two\n',
  ].join(''));
  assert.equal(before, '\u001b[2mGetting alpine ready\u001b[0m\n');
  assert.deepEqual(steps.map((one) => [one.name, one.end]), [['Build', 'failure'], ['', 'skipped'], ['Tell', null]]);
  assert.equal(steps[0]?.text, 'one\n\u001b[1;31mIt broke\u001b[0m\n');
  assert.deepEqual([steps[0]?.began, steps[0]?.ended], [1000, 3000]);
});

test('steps beside each other keep their own lines', () => {
  const { steps } = stepsIn([sign({ step: 0, name: 'a', at: 1 }), 'a1\n', sign({ step: 1, name: 'b', at: 1 }), 'b1\n', sign({ step: 0, at: 2 }), 'a2\n', sign({ step: 1, at: 3 }), 'b2'].join(''));
  assert.deepEqual(steps.map((one) => one.text), ['a1\na2\n', 'b1\nb2']);
});

test('nothing a job prints can break the page', () => {
  // Half of a line has arrived, and somebody who controls a computer sends nonsense.
  for (const odd of ['##[nbk]{"step":0,"na', '##[nbk]null\n', '##[nbk]{"step":1e9,"name":"x"}\n', '##[nbk]{"step":-1}\n', '##[nbk]{"step":"x"}\n', '##[nbk]\n']) {
    const { steps } = stepsIn(`${sign({ step: 0, name: 'a', at: 1 })}x\n${odd}`);
    assert.equal(steps.length, 1, odd);
  }
});

test('records say nothing they should not', () => {
  const run = runOf({ kind: 'run', id: 'r', fields: { state: 'exploded', number: 3 } });
  assert.deepEqual([run.state, run.number, run.pull, run.notes], ['waiting', 3, null, []]);
  const job = (place: number, nth: number) => jobOf({ kind: 'run_job', id: `${place}${nth}`, fields: { place, nth } });
  assert.deepEqual(inOrder([job(1, 1), job(0, 0), job(1, 0)]).map((one) => one.id), ['00', '10', '11']);
});

test('images are written one in a line', () => {
  const text = 'ubuntu-latest = my/image:1\n\n nonsense\nbox=other';
  assert.deepEqual(imagesIn(text), [{ label: 'ubuntu-latest', image: 'my/image:1' }, { label: 'box', image: 'other' }]);
  assert.equal(imagesAs(imagesIn(text)), 'ubuntu-latest = my/image:1\nbox = other');
  assert.deepEqual([took(0, 4400), took(0, 64_000), took(0, 7_260_000)], ['4 s', '1 min 4 s', '2 h 1 min']);
});
