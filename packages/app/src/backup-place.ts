// What the form asks for each kind of place for backups, and what the server gets.

import type { BackupPlace, Input, Problem } from '@node-black/client';
import type { Field, Values } from '@node-black/ui';

type Add = Input<'add_backup'>;
type Way = BackupPlace['way'];
const is = (...ways: Way[]) => (values: Values): boolean => ways.includes(values.way as Way);
const more = (way: Way) => (values: Values): boolean => values.more === true && is(way)(values);

/** Some things have another name in each world. Each has its own field, and the part
 * before the `:` is what it is for the server. */
const all: readonly Field[] = [
  {
    id: 'way', name: 'Where they go', holds: { one_of: ['s3', 'sftp', 'folder'] }, required: true,
    options: {
      s3: { name: 'A bucket', note: 'Amazon S3, R2, Backblaze, MinIO, Garage and others' },
      sftp: { name: 'Another server', note: 'Any with SSH, such as a box at a friend’s home' },
      folder: { name: 'A folder on this server', note: 'On another disk. A fire takes both' },
    },
  },
  { id: 'folder:here', name: 'Folder', holds: 'text', required: true, example: '/mnt/copies/tidewater', help: 'The whole path on the computer that runs the server. It is made if it is not there.', when: is('folder') },
  { id: 'server:s3', name: 'Address', holds: 'text', example: 'https://s3.example.org', help: 'Leave it empty for Amazon.', when: is('s3') },
  { id: 'folder:s3', name: 'Bucket', holds: 'text', required: true, example: 'harbor/backup', help: 'With a folder in it, if the bucket has other things as well.', when: is('s3') },
  { id: 'user:s3', name: 'Access key', holds: 'text', required: true, help: 'Best is one that only opens this bucket.', when: is('s3') },
  { id: 'password:s3', name: 'Secret key', holds: 'secret', required: true, when: is('s3') },
  { id: 'server', name: 'Server', holds: 'text', required: true, example: 'nas.home:22', when: is('sftp') },
  { id: 'folder', name: 'Folder', holds: 'text', example: '/srv/backup', help: 'It is made if it is not there. Without a / in front, it is in the folder of whoever signs in.', when: is('sftp') },
  { id: 'user', name: 'Name', holds: 'text', required: true, example: 'sam', when: is('sftp') },
  { id: 'password', name: 'Password', holds: 'secret', when: is('sftp') },
  { id: 'key', name: 'Private key', holds: 'secret', long: true, help: 'In place of a password. Paste all of the file.', when: is('sftp') },
  { id: 'phrase', name: 'Password of the private key', holds: 'secret', when: (values) => is('sftp')(values) && typeof values.key === 'string' && values.key !== '' },
  { id: 'every', name: 'How often', holds: { one_of: ['60', '360', '1440'] }, required: true, options: { 60: { name: 'Every hour' }, 360: { name: 'Every 6 hours' }, 1440: { name: 'Every day' } } },
  { id: 'more', name: 'More', holds: 'bool', when: is('s3', 'sftp') },
  { id: 'region', name: 'Region', holds: 'text', example: 'eu-central-1', help: 'Usually found by itself.', when: more('s3') },
  { id: 'server_key', name: 'Key of the server', holds: 'text', example: 'SHA256:…', help: 'Kept from the first time on. With another one, nothing is sent. Empty it to take a new one.', when: more('sftp') },
];

const plain = (id: string): string => id.split(':')[0] ?? id;

/** The form for a new place, or for one that is there. That one stays where it is, and
 * a secret that is left empty stays the same. */
export function fieldsOf(place?: BackupPlace): readonly Field[] {
  if (!place) return all;
  const stays = ['way', 'server', 'folder'];
  return all.filter((one) => !stays.includes(plain(one.id))).map((one) => {
    const field = one.id === 'every' && !['60', '360', '1440'].includes(String(place.every))
      ? { ...one, holds: { one_of: [String(place.every), '60', '360', '1440'] }, options: { ...one.options, [place.every]: { name: `Every ${place.every} minutes` } } }
      : one;
    return field.holds === 'secret' ? { ...field, required: false, help: 'Leave it empty to keep the one from before.' } : field;
  });
}

/** What the form begins with. */
export function startOf(place?: BackupPlace): Values {
  if (!place) return { way: 's3', every: '60' };
  const known = all.flatMap((one): [string, string][] => {
    const value = place[plain(one.id) as keyof BackupPlace];
    return typeof value === 'string' && (one.when?.({ way: place.way, more: true }) ?? true) ? [[one.id, value]] : [];
  });
  return { ...Object.fromEntries(known), way: place.way, every: String(place.every), more: place.failing !== null && place.server_key !== null };
}

/** What the server gets: only what is on the screen and was filled in. */
export function givenOf(values: Values, place?: BackupPlace): Add {
  const way = (place?.way ?? values.way) as Way;
  const open = { ...values, way, more: true };
  const seen = Object.fromEntries(all.flatMap((one): [string, string][] => {
    const value = values[one.id];
    if (one.id === 'more' || one.id === 'every' || typeof value !== 'string' || !(one.when?.(open) ?? true)) return [];
    // Without a key there, a new one is taken. Everything else that is empty says nothing.
    if (value === '' && !(place && one.id === 'server_key')) return [];
    return [[plain(one.id), one.holds === 'secret' ? value : value.trim()]];
  }));
  return {
    way,
    folder: place?.folder ?? seen.folder ?? '',
    server: place?.server ?? seen.server ?? null,
    user: seen.user ?? null,
    password: seen.password ?? null,
    key: seen.key ?? null,
    phrase: seen.phrase ?? null,
    region: seen.region ?? null,
    server_key: seen.server_key ?? null,
    every: Number(values.every ?? 60),
  };
}

/** The same place again, as it was. The server still knows its password for a while. */
export const againOf = (place: BackupPlace): Add => givenOf(startOf(place), place);

/** What a place is called on the screen, and which server it is on. */
export function calledOf(place: BackupPlace): { name: string; on?: string } {
  if (place.way === 'folder') return { name: place.path };
  const server = place.server?.replace(/^\w+:\/\//, '') || `Amazon${place.region ? `, ${place.region}` : ''}`;
  return { name: place.folder || 'The folder of ' + (place.user ?? 'whoever signs in'), on: server };
}

/** What is wrong, by the field on the screen that it is about. If that one is not
 * there, it stands below all of them. */
export function wrongIn(e: unknown, fields: readonly Field[], values: Values): Record<string, string> {
  const wrong = e instanceof Error && 'wrong' in e ? (e as Problem).wrong : undefined;
  if (wrong?.error !== 'bad_input') return { '': e instanceof Error ? e.message : String(e) };
  const seen = fields.find((one) => plain(one.id) === wrong.field && (one.when?.(values) ?? true));
  return { [seen?.id ?? '']: wrong.why.slice(0, 1).toUpperCase() + wrong.why.slice(1) };
}
