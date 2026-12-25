import assert from 'node:assert/strict';
import { test } from 'node:test';
import { forServer } from '../src/sign-in.ts';

test('what a passkey worked out never goes to the server', () => {
  // What browsers put together by themselves, results and all.
  const said = { id: 'k1', rawId: 'k1', type: 'public-key', response: { signature: 'x' }, clientExtensionResults: { credProps: { rk: true }, prf: { enabled: true, results: { first: 'c2VjcmV0' } } } };
  const sent = forServer(said);
  assert.deepEqual(sent, { ...said, clientExtensionResults: { credProps: { rk: true } } });
  assert.ok(!JSON.stringify(sent).includes('c2VjcmV0'));
  assert.ok('prf' in said.clientExtensionResults, 'the one of the browser is not changed');
  for (const other of [null, 'x', { id: 'k1' }]) assert.deepEqual(forServer(other), other);
});
