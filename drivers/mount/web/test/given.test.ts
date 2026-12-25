import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { Values } from '@node-black/ui';
import { fieldsOf, givenOf, nameOf, startOf, wrongIn } from '../src/given.ts';

const shown = (values: Values, connected?: string) => fieldsOf(connected).filter((one) => one.when?.(values) ?? true).map((one) => one.id);

test('asks each world for what it knows, and no more', () => {
  assert.deepEqual(shown({ way: 's3' }), ['way', 'server:s3', 'folder:s3', 'user:s3', 'password:s3', 'more']);
  assert.deepEqual(shown({ way: 'webdav' }), ['way', 'server:dav', 'folder', 'user', 'password', 'more']);
  assert.deepEqual(shown({ way: 'ftp' }), ['way', 'server', 'folder', 'user', 'password', 'more']);
  assert.deepEqual(shown({ way: 'sftp' }), ['way', 'server', 'folder', 'user', 'password', 'key', 'more']);
  assert.ok(shown({ way: 'sftp', key: '-----BEGIN' }).includes('phrase'));
  assert.deepEqual(shown({ way: 's3', more: true }).slice(-3), ['region', 'keep', 'inside']);
});

test('gives the driver its own words, and nothing left over from another choice', () => {
  const values = { way: 's3', server: 'nas.home', 'folder:s3': ' photos/2026 ', 'user:s3': 'AKIA', 'password:s3': ' s ', region: 'eu-central-1', keep: 0, more: false, name: 'Photos' };
  assert.deepEqual(givenOf(values, fieldsOf()), { way: 's3', folder: 'photos/2026', user: 'AKIA', password: ' s ', region: 'eu-central-1', keep: 0 });
  assert.deepEqual(givenOf({ ...values, way: 'sftp', key: '' }, fieldsOf()), { way: 'sftp', server: 'nas.home', keep: 0 });
});

test('begins with what is known, and never with a secret', () => {
  const own = { way: 's3', folder: 'photos', user: 'AKIA', region: 'eu-central-1', keep: 5, password: 'never there', versions: true };
  const start = startOf(own);
  assert.deepEqual([start['folder:s3'], start['user:s3'], start.keep, start['password:s3']], ['photos', 'AKIA', 5, undefined]);
  // Nothing was typed, so nothing changes.
  assert.deepEqual(givenOf(start, fieldsOf('s3')), { way: 's3', folder: 'photos', user: 'AKIA', region: 'eu-central-1', keep: 5 });
  assert.deepEqual(fieldsOf('s3')[0]?.holds, { one_of: ['s3'] });
  assert.ok(fieldsOf('s3').every((one) => one.holds !== 'secret' || !one.required));
});

test('finds a name', () => {
  assert.equal(nameOf({ way: 's3', folder: 'photos/2026/' }), '2026');
  assert.equal(nameOf({ way: 'sftp', server: 'nas.home:2222' }), 'nas.home');
  assert.equal(nameOf({ way: 'webdav', server: 'https://cloud.example.org/dav/files/sam' }), 'cloud.example.org');
  assert.equal(nameOf({ way: 's3' }), 'Another server');
});

test('puts what is wrong where somebody can change it', () => {
  const wrong = (field: string, why: string) => Object.assign(new Error(why), { wrong: { error: 'bad_input', field, why } });
  const fields = fieldsOf();
  assert.deepEqual(wrongIn(wrong('folder', 'there is no bucket with this name'), fields, { way: 's3' }), { 'folder:s3': 'There is no bucket with this name' });
  assert.deepEqual(wrongIn(wrong('folder', 'is not there'), fields, { way: 'ftp' }), { folder: 'Is not there' });
  assert.deepEqual(wrongIn(wrong('host', 'nas is in a private network'), fields, { way: 's3' }), { 'server:s3': 'Nas is in a private network' });
  assert.deepEqual(wrongIn(wrong('server_key', 'it shows another key'), fields, { way: 'sftp' }), { '': 'It shows another key' });
  assert.deepEqual(wrongIn(new Error('no connection'), fields, {}), { '': 'no connection' });
});
