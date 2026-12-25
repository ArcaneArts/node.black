import assert from 'node:assert/strict';
import { test } from 'node:test';
import { endOf, inside, linesOf, placeOf } from '../src/model.ts';
import { idOf } from '../stand-in/index.ts';

const BRANCHES = [{ name: 'main' }, { name: 'fix/login' }, { name: 'fix/login-page' }];
const ID = '9fceb02d0ae598e95dc970b74767f19372d61af8';

test('a path is taken apart into a branch and what is on it', () => {
  assert.deepEqual(placeOf('main/src/main.rs', BRANCHES), { name: 'main', fixed: false, path: 'src/main.rs' });
  assert.deepEqual(placeOf('fix/login/src', BRANCHES), { name: 'fix/login', fixed: false, path: 'src' });
  assert.deepEqual(placeOf('fix/login-page', BRANCHES), { name: 'fix/login-page', fixed: false, path: '' });
  assert.deepEqual(placeOf(`${ID}/src`, BRANCHES), { name: ID, fixed: true, path: 'src' });
  assert.equal(placeOf('fix', BRANCHES), null);
  assert.equal(placeOf('gone/src', BRANCHES), null);
});

test('a link in a file leads into the same version, or says that it leaves', () => {
  assert.equal(inside('README.md', 'docs/a.md'), 'docs/a.md');
  assert.equal(inside('docs/deep/a.md', '../b.md#part'), 'docs/b.md');
  assert.equal(inside('docs/a.md', '/src/main.rs'), 'src/main.rs');
  assert.equal(inside('a.md', 'tide%20table.md'), 'tide table.md');
  assert.equal(inside('a.md', '100%.md'), '100%.md');
  for (const out of ['../secret.md', 'https://example.org/a.md', '//example.org/a.md', '#part', 'javascript:alert(1)']) assert.equal(inside('a.md', out), null, out);
});

test('lines in an address', () => {
  assert.deepEqual(linesOf('12'), [12, 12]);
  assert.deepEqual(linesOf('12-20'), [12, 20]);
  assert.deepEqual(linesOf('20-12'), [12, 20]);
  for (const odd of [null, '', '0', 'x', '1-', '1-2-3', '99999999999']) assert.equal(linesOf(odd), null, String(odd));
});

test('small things', () => {
  assert.equal(endOf('src/main.rs'), 'main.rs');
  assert.equal(endOf('main.rs'), 'main.rs');
  assert.match(idOf('first'), /^[0-9a-f]{40}$/);
  assert.notEqual(idOf('first'), idOf('second'));
});
