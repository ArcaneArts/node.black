// Everything about encryption, and nothing else. Two known pieces do it: age,
// wherever a key is given to somebody, and XChaCha20-Poly1305 for entries.
// `docs/VAULT.md` says how they fit together.

import { xchacha20poly1305 } from '@noble/ciphers/chacha.js';
import { hkdf } from '@noble/hashes/hkdf.js';
import { sha256 } from '@noble/hashes/sha2.js';
import { Decrypter, Encrypter, generateX25519Identity, identityToRecipient } from 'age-encryption';

/** The keys of a vault, by generation. */
export type Keys = ReadonlyMap<number, Uint8Array>;

/** Something that was encrypted does not open: it was changed, belongs elsewhere,
 * or is for another key. Never says more, because nobody can tell which. */
export class Unopened extends Error {
  constructor(message = 'This does not open with your key') {
    super(message);
    this.name = 'Unopened';
  }
}

const VERSION = 'v1';
/** Entries are filled up to steps of this many bytes, so that their length says
 * little about them. */
const STEP = 256;
const NONCE = 24;

const utf8 = new TextEncoder();
const random = (many: number): Uint8Array => crypto.getRandomValues(new Uint8Array(many));

export function toText(bytes: Uint8Array): string {
  let out = '';
  for (let i = 0; i < bytes.length; i += 0x2000) out += String.fromCharCode(...bytes.subarray(i, i + 0x2000));
  return btoa(out).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}
export function toBytes(text: string): Uint8Array {
  if (!/^[\w-]*$/.test(text)) throw new Unopened();
  return Uint8Array.from(atob(text.replace(/-/g, '+').replace(/_/g, '/')), (letter) => letter.charCodeAt(0));
}

/** Whether there is anything to encrypt with: a page over HTTPS, or on this very
 * computer. Anybody on the way could change our program otherwise. */
export const canEncrypt = (): boolean => globalThis.isSecureContext !== false && typeof crypto.subtle === 'object';

// Your key, and the key of a file.

/** `AGE-SECRET-KEY-1…` */
export const newIdentity = (): Promise<string> => generateX25519Identity();
/** `age1…`, for everybody to see. */
export const publicOf = (identity: string): Promise<string> => identityToRecipient(identity);

/** A short code of a public key, for two people or two devices to compare. Sixty
 * bits: one graphics card that makes a thousand million keys a second needs
 * decades for one that has the same. With forty it was an afternoon, and a server
 * knows the key of a person long before anybody compares it. Letters that look
 * alike are left out. */
export function codeOf(publicKey: string): string {
  const letters = '0123456789ABCDEFGHJKMNPQRSTVWXYZ';
  const hash = sha256(utf8.encode(`node.black key code 1\n${publicKey}`));
  const twelve = Array.from({ length: 12 }, (_, i) => {
    const bit = i * 5;
    const two = ((hash[bit >> 3] ?? 0) << 8) | (hash[(bit >> 3) + 1] ?? 0);
    return letters[(two >> (11 - (bit & 7))) & 31];
  }).join('');
  return `${twelve.slice(0, 4)}-${twelve.slice(4, 8)}-${twelve.slice(8)}`;
}

// The key of a vault.

export const newKey = (): Uint8Array => random(32);
/** What a device remembers of a key without having it. */
export const nameOf = (key: Uint8Array): string => toText(hkdf(sha256, key, undefined, utf8.encode('node.black vault key name 1'), 16));

/** Whom a box is for: a user by ID, or the file. */
export interface For {
  vault: string;
  for: string;
}

/** The key of a vault, for one person or the file. */
export async function makeBox(publicKey: string, to: For, gen: number, key: Uint8Array): Promise<string> {
  const age = new Encrypter();
  age.addRecipient(publicKey);
  return toText(await age.encrypt(JSON.stringify({ vault: to.vault, for: to.for, gen, key: toText(key) })));
}

export async function openBox(identity: string, box: string, to: For): Promise<{ gen: number; key: Uint8Array }> {
  try {
    const age = new Decrypter();
    age.addIdentity(identity);
    const inside = JSON.parse(await age.decrypt(toBytes(box), 'text')) as { vault?: unknown; for?: unknown; gen?: unknown; key?: unknown };
    const key = typeof inside.key === 'string' ? toBytes(inside.key) : new Uint8Array();
    if (inside.vault !== to.vault || inside.for !== to.for || typeof inside.gen !== 'number' || key.length !== 32) throw new Unopened();
    return { gen: inside.gen, key };
  } catch {
    throw new Unopened();
  }
}

/** Your key, for another device of yours. */
export async function wrapIdentity(publicKey: string, identity: string): Promise<string> {
  const age = new Encrypter();
  age.addRecipient(publicKey);
  return toText(await age.encrypt(identity));
}
export async function unwrapIdentity(mine: string, wrapped: string): Promise<string> {
  try {
    const age = new Decrypter();
    age.addIdentity(mine);
    return readIdentity(await age.decrypt(toBytes(wrapped), 'text'));
  } catch {
    throw new Unopened();
  }
}

/** The key in a text, such as the file somebody kept. */
export function readIdentity(text: string): string {
  const found = /AGE-SECRET-KEY-1[0-9A-Z]{58}/.exec(text.toUpperCase());
  if (!found) throw new Unopened('There is no key in this file');
  return found[0];
}

// Entries, and whatever else is in a vault.

/** Where something belongs. It opens nowhere else. */
export interface Where {
  vault: string;
  /** The ID of the entry, or the name of something there is one of. */
  id: string;
  part: 'show' | 'hide' | 'people' | 'link';
}
const about = ({ vault, id, part }: Where, gen: number): Uint8Array => utf8.encode(`node.black vault 1\n${vault}\n${id}\n${part}\n${gen}`);

export function seal(gen: number, key: Uint8Array, where: Where, value: unknown): string {
  const text = utf8.encode(JSON.stringify(value));
  // JSON may have spaces at its end.
  const filled = new Uint8Array(Math.ceil((text.length + 1) / STEP) * STEP).fill(0x20);
  filled.set(text);
  const nonce = random(NONCE);
  const sealed = xchacha20poly1305(key, nonce, about(where, gen)).encrypt(filled);
  const all = new Uint8Array(NONCE + sealed.length);
  all.set(nonce);
  all.set(sealed, NONCE);
  return `${VERSION}.${gen}.${toText(all)}`;
}

export function unseal(keys: Keys, where: Where, sealed: string): unknown {
  try {
    const [version, number, text = '', ...more] = sealed.split('.');
    const gen = Number(number);
    const key = keys.get(gen);
    if (version !== VERSION || !key || more.length > 0 || String(gen) !== number) throw new Unopened();
    const all = toBytes(text);
    const open = xchacha20poly1305(key, all.subarray(0, NONCE), about(where, gen)).decrypt(all.subarray(NONCE));
    return JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(open)) as unknown;
  } catch {
    throw new Unopened();
  }
}

/** The key before, for whoever has the next one. It also proves that whoever made
 * the next one had this one. */
export const makeLink = (vault: string, gen: number, key: Uint8Array, before: Uint8Array): string => seal(gen, key, { vault, id: 'vault', part: 'link' }, toText(before));

/** Every key there was, from the newest one down. */
export function follow(vault: string, gen: number, key: Uint8Array, links: readonly { gen: number; link: string }[]): Map<number, Uint8Array> {
  const keys = new Map([[gen, key]]);
  for (let at = gen; at > 1; at--) {
    const link = links.find((one) => one.gen === at);
    const before = link && unseal(keys, { vault, id: 'vault', part: 'link' }, link.link);
    // It has to be the one of this very step, or an old one could be put here.
    if (typeof before !== 'string' || !link?.link.startsWith(`${VERSION}.${at}.`)) throw new Unopened();
    keys.set(at - 1, toBytes(before));
  }
  return keys;
}

// Your key, encrypted with something only you have.

/** What a passkey is asked to work out. The answer is the same each time, only
 * for this passkey and this site. */
export const ASKS_PASSKEY = utf8.encode('node.black vault, your key, 1');
const ofPasskey = (answer: Uint8Array): Uint8Array => hkdf(sha256, answer, undefined, utf8.encode('node.black your key by passkey 1'), 32);

export function lockIdentity(answer: Uint8Array, user: string, identity: string): string {
  const nonce = random(NONCE);
  const locked = xchacha20poly1305(ofPasskey(answer), nonce, utf8.encode(`node.black your key 1\n${user}`)).encrypt(utf8.encode(identity));
  return `${toText(nonce)}.${toText(locked)}`;
}
export function unlockIdentity(answer: Uint8Array, user: string, locked: string): string {
  try {
    const [nonce = '', text = ''] = locked.split('.');
    return readIdentity(new TextDecoder().decode(xchacha20poly1305(ofPasskey(answer), toBytes(nonce), utf8.encode(`node.black your key 1\n${user}`)).decrypt(toBytes(text))));
  } catch {
    throw new Unopened();
  }
}
