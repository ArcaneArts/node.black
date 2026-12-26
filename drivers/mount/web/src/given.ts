// What the form asks for each way to connect, and what the driver gets.

import type { Problem } from '@node-black/client';
import type { Field, Value, Values } from '@node-black/ui';

export type Way = 's3' | 'sftp' | 'webdav' | 'ftps' | 'ftp';
const is = (...ways: Way[]) => (values: Values): boolean => ways.includes(values.way as Way);
const more = (values: Values): boolean => values.more === true;

/** What the core keeps to take things back, if nobody says otherwise. */
const KEEP = 1024;

/** Some things have another name in each world. Each has its own field, and the
 * part before the `:` is what it is for the driver. */
const all: readonly Field[] = [
  {
    id: 'way', name: 'Kind of server', holds: { one_of: ['s3', 'sftp', 'webdav', 'ftps', 'ftp'] }, required: true,
    options: {
      s3: { name: 'S3', note: 'Amazon, R2, Backblaze, MinIO, Garage' },
      sftp: { name: 'SFTP', note: 'Any server with SSH, and most boxes at home' },
      webdav: { name: 'WebDAV', note: 'Nextcloud, ownCloud and others' },
      ftps: { name: 'FTP with TLS', note: 'Older web space' },
      ftp: { name: 'FTP', note: 'Without encryption, so only in your own network' },
    },
  },
  { id: 'server', name: 'Server', holds: 'text', required: true, example: 'nas.home:22', when: is('sftp', 'ftps', 'ftp') },
  { id: 'server:dav', name: 'Address', holds: 'text', required: true, example: 'https://cloud.example.org/remote.php/dav/files/sam', when: is('webdav') },
  { id: 'server:s3', name: 'Address', holds: 'text', example: 'https://s3.example.org', help: 'Leave it empty for Amazon.', when: is('s3') },
  { id: 'folder:s3', name: 'Bucket', holds: 'text', required: true, example: 'photos', help: 'Write photos/2026 to connect only that folder in it.', when: is('s3') },
  { id: 'folder', name: 'Folder', holds: 'text', example: '/srv/photos', help: 'Leave it empty to start where the server puts you.', when: is('sftp', 'webdav', 'ftps', 'ftp') },
  { id: 'user:s3', name: 'Access key', holds: 'text', required: true, when: is('s3') },
  { id: 'password:s3', name: 'Secret key', holds: 'secret', required: true, when: is('s3') },
  { id: 'user', name: 'Name', holds: 'text', required: true, example: 'sam', when: is('sftp', 'webdav', 'ftps', 'ftp') },
  { id: 'password', name: 'Password', holds: 'secret', when: is('sftp', 'webdav', 'ftps', 'ftp') },
  { id: 'key', name: 'Private key', holds: 'secret', long: true, help: 'Instead of a password. Paste all of the file.', when: is('sftp') },
  { id: 'phrase', name: 'Password of the private key', holds: 'secret', when: (values) => is('sftp')(values) && typeof values.key === 'string' && values.key !== '' },
  { id: 'more', name: 'More', holds: 'bool' },
  { id: 'region', name: 'Region', holds: 'text', example: 'eu-central-1', help: 'Usually found by itself.', when: (values) => more(values) && is('s3')(values) },
  { id: 'server_key', name: 'Key of the server', holds: 'text', example: 'SHA256:…', help: 'Kept from the first time on. With another one, nothing is sent.', when: (values) => more(values) && is('sftp')(values) },
  { id: 'keep', name: 'Copies to take things back', holds: 'number', unit: 'MB', help: 'Before something over there is replaced or removed, a copy stays here. The oldest go first.', when: more },
  { id: 'inside', name: 'Find words inside files', holds: 'bool', help: 'Every file up to 8 MB is read once for that. Some providers charge for it.', when: more },
];

/** The form. With the way that it is connected already, that one stays, and a
 * secret that is left empty stays the same. */
export function fieldsOf(connected?: string): readonly Field[] {
  if (connected === undefined) return all;
  const again = (one: Field): Field => {
    if (one.id === 'way') return { ...one, holds: { one_of: [connected] } };
    if (one.holds !== 'secret') return one;
    return { ...one, required: false, help: 'Leave it empty to keep the one from before.', when: one.id === 'phrase' ? is('sftp') : one.when };
  };
  return all.map(again);
}

const plain = (id: string): string => id.split(':')[0] ?? id;

/** What the form begins with. */
export function startOf(own?: Readonly<Record<string, unknown>>): Values {
  if (!own) return { way: 's3', keep: KEEP };
  const known = all.flatMap((one): [string, Value][] => {
    const value = own[plain(one.id)];
    return one.holds !== 'secret' && (typeof value === 'string' || typeof value === 'number' || typeof value === 'boolean') ? [[one.id, value]] : [];
  });
  return { keep: KEEP, ...Object.fromEntries(known) };
}

/** What the driver gets: only what is on the screen and was filled in. What
 * stands behind "More" counts too if that is closed again. */
export function givenOf(values: Values, fields: readonly Field[]): Record<string, Value> {
  const open = { ...values, more: true };
  return Object.fromEntries(fields.flatMap((one): [string, Value][] => {
    const value = values[one.id];
    if (one.id === 'more' || value === undefined || value === null || value === '' || !(one.when?.(open) ?? true)) return [];
    return [[plain(one.id), typeof value === 'string' && one.holds !== 'secret' ? value.trim() : value]];
  }));
}

/** What the folder is called here, if nobody says: the last part of the way to it,
 * or the server. */
export function nameOf(given: Readonly<Record<string, Value>>): string {
  const last = (text: Value | undefined): string => String(text ?? '').split('/').filter(Boolean).at(-1) ?? '';
  const host = String(given.server ?? '').replace(/^\w+:\/\//, '').split(/[/:]/)[0] ?? '';
  return last(given.folder) || host || 'Another server';
}

/** What is wrong, by the field on the screen that it is about. If that one is not
 * there, it stands below all of them. */
export function wrongIn(e: unknown, fields: readonly Field[], values: Values): Record<string, string> {
  const wrong = e instanceof Error && 'wrong' in e ? (e as Problem).wrong : undefined;
  if (wrong?.error !== 'bad_input') return { '': e instanceof Error ? e.message : String(e) };
  // What the connection itself says is about the address, such as that nobody allowed it.
  const about = wrong.field === 'host' ? 'server' : wrong.field;
  const seen = fields.find((one) => plain(one.id) === about && (one.when?.(values) ?? true));
  const why = wrong.why.slice(0, 1).toUpperCase() + wrong.why.slice(1);
  return { [seen?.id ?? '']: why };
}
