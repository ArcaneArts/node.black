// A small made-up organization for the editor to link to.

import type { Added, Found } from '../src/index.ts';

export const NODES: Found[] = [
  { address: 'node:dana', name: 'Dana', about: 'Person', person: true },
  { address: 'node:sam', name: 'Sam', about: 'Person', person: true },
  { address: 'node:lee', name: 'Lee', about: 'Person', person: true },
  { address: 'node:claude', name: 'Claude', about: 'Avatar', person: true },
  { address: 'node:h4ndb', name: 'Handbook', about: '/projects' },
  { address: 'node:br13f', name: 'Launch brief', about: '/projects/api' },
  { address: 'node:c0de', name: 'api', about: 'Repository' },
  { address: 'node:c4l', name: 'Harbor calendar', about: '/projects' },
  { address: 'node:ph0to', name: 'the small boat.jpg', about: '/projects/pictures' },
  { address: 'node:t4ble', name: 'Tasks', about: 'Table' },
];

export async function find(query: string, want: 'anything' | 'people'): Promise<Found[]> {
  await new Promise((done) => setTimeout(done, 20));
  const words = query.toLowerCase().split(' ').filter(Boolean);
  const fits = NODES.filter((one) => words.every((word) => one.name.toLowerCase().split(/[\s.]/).some((part) => part.startsWith(word))));
  // Nothing is called that yet, so it can be made. That takes a moment.
  if (want === 'anything' && fits.length === 0 && /^[A-Z]\w{3}/.test(query)) return [{ address: '', name: query, about: 'New page', make: () => new Promise((made) => setTimeout(() => made({ address: 'node:made', name: query }), 300)) }];
  return want === 'people' ? fits.toSorted((a, b) => Number(b.person ?? false) - Number(a.person ?? false)) : fits;
}

const water = (sky: string, sea: string) => `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="560"><rect width="1200" height="560" fill="${sky}"/><rect y="330" width="1200" height="230" fill="${sea}"/><path d="M420 330h330l-60 70H480z" fill="#f4f1ea"/><path d="M590 120v200h130z" fill="#fff"/><circle cx="960" cy="140" r="46" fill="#fff6d8"/></svg>`)}`;

const added = new Map<string, string>();

export function picture(address: string): string | null {
  if (address === 'node:ph0to' || address === 'pictures/boat.jpg') return water('#b9d3dc', '#4b7f8f');
  return added.get(address) ?? null;
}

export async function add(file: File): Promise<Added> {
  const bytes = new Uint8Array(await file.arrayBuffer());
  const address = `node:new${added.size + 1}`;
  added.set(address, `data:${file.type};base64,${btoa(String.fromCharCode(...bytes))}`);
  return { address, words: file.name.replace(/\.\w+$/, '') };
}

export const opened: unknown[] = [];

/** What `https://bench.example/t4ble` leads to. */
export function ours(address: string): Promise<Found | null> | null {
  const id = /^https:\/\/bench\.example\/(\w+)$/.exec(address)?.[1];
  return id ? Promise.resolve(NODES.find((one) => one.address === `node:${id}`) ?? null) : null;
}
