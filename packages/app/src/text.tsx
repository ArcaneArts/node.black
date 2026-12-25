// What text may ask of the app, in a page as well as in a comment: things to
// link to, pictures, and where a link goes.

import { type Client, type Entry, hasPath, isRef, newId, partOf, pathOf, refWith, useClient, useNode } from '@node-black/client';
import type { Kind } from '@node-black/editor';
import { Canvas, List, say } from '@node-black/ui';
import { useState } from 'react';
import { go, readRoute, toPath, toRef } from './route.ts';
import { useKinds, useWay } from './setup.tsx';
import { nameFor, titleOf } from './text/names.ts';

export type TextHosts = Pick<Extract<Kind, { kind: 'page' }>, 'find' | 'open' | 'ours' | 'picture' | 'add'>;

/** `pictures/boat.png` in a file, as a path in the tree. */
export function pathFrom(folder: string | null, to: string): string | null {
  if (/^[a-z][a-z0-9+.-]*:/i.test(to) || to.startsWith('#') || to.startsWith('//')) return null;
  const out = to.startsWith('/') ? [] : folder?.split('/').filter(Boolean);
  if (!out) return null;
  for (const part of (to.split(/[?#]/)[0] ?? '').split('/')) {
    if (part === '..') out.pop();
    else if (part && part !== '.') out.push(decode(part));
  }
  return `/${out.join('/')}`;
}
function decode(part: string): string {
  try {
    return decodeURIComponent(part);
  } catch {
    return part;
  }
}

/** Markdown as one line of plain words, for where there is no room for more. It
 * may be cut off anywhere, also in the middle of a link. */
export const plainly = (markdown: string): string => markdown
  .replace(/!?\[([^\]]*)\]\([^)]*\)?/g, '$1')
  .replace(/^\s*(#{1,6}|>|[-*+]|\d+\.)\s+/gm, '')
  .replace(/\*\*|__|~~|`/g, '')
  .replace(/\s+/g, ' ')
  .trim();

/** For `TextEditor`, and without a node for comments and messages. `visit` is
 * `useVisit()`, and `origin` the address of the server. Links and
 * pictures with a plain path start at the folder the node is in, and files that
 * are dropped into the text go there. */
export function textHosts(client: Client, node?: Pick<Entry, 'above'>, visit: (ref: string) => void = (ref) => go(toRef(ref)), origin: string = typeof location === 'undefined' ? '' : location.origin): TextHosts {
  const into = node?.above.at(-1);
  const parent = node && into && { ...into, above: node.above.slice(0, -1) };
  // Without a path to it, nothing beside this page can be named.
  const folder = !node ? '/' : parent && hasPath(parent) ? pathOf(parent) : null;
  return {
    find: async (query, want) => {
      if (want === 'people') return (await client.ask('users', { text: query, limit: 8 })).items.map((one) => ({ address: `node:${one.id}`, name: one.name, about: one.avatar ? 'AI' : one.handle, person: true }));
      const found = (await client.ask('suggest', { text: query, limit: 8 }).catch(() => [])).map((one) => (one.user
        ? { address: `node:${one.user.id}`, name: one.name, about: one.user.avatar ? 'AI' : 'Person', person: true }
        : { address: one.ref, name: titleOf(one.name), about: one.above.map((each) => each.name).join(' / ') }));
      // A link can come before what it leads to.
      const name = query.trim();
      if (!parent || client.entry(parent.ref)?.level === 'read' || name.length < 2 || found.some((one) => one.name.toLowerCase() === name.toLowerCase())) return found;
      return [...found, { address: '', name, about: 'New note', make: async () => {
        const id = newId();
        client.do('create', { in: parent.ref, id, name: nameFor(name), kind: 'note', text: `# ${name}\n\n`, rename: true });
        return { address: `node:${id}`, name };
      } }];
    },
    ours: (address) => {
      const to = refIn(address, origin);
      return to === null ? null : nameIt(client, to);
    },
    open: (to) => {
      if ('name' in to) {
        void client.ask('search', { text: to.name, limit: 5 }).then(({ items }) => {
          const found = items.find((one) => one.title.toLowerCase().replace(/\.\w+$/, '') === to.name.toLowerCase()) ?? items[0];
          if (found) visit(found.ref);
          else say(`There is nothing called ${to.name}`);
        });
        return;
      }
      const path = pathFrom(folder, to.address);
      if (isRef(to.address)) visit(to.address);
      else if (/^(https?|mailto|tel):/i.test(to.address)) window.open(to.address, '_blank', 'noopener,noreferrer');
      else if (path) go(toPath(path));
    },
    // Pictures from other servers are not loaded: that tells them who reads.
    picture: (address) => {
      if (isRef(address)) return client.wire.address({ ref: address });
      if (/^data:image\//i.test(address)) return address;
      const path = pathFrom(folder, address);
      return path && client.wire.address({ ref: path });
    },
    ...(into && {
      add: async (file: File) => {
        const { entry } = await client.do('create', { in: into.ref, name: file.name, rename: true }, { bytes: file }).done;
        return { address: entry.ref, words: entry.name };
      },
    }),
  };
}

/** What one of our own addresses leads to, as a ref or a path. */
export function refIn(address: string, origin: string): string | null {
  if (!origin || !URL.canParse(address)) return null;
  const at = new URL(address);
  if (at.origin !== origin) return null;
  const route = readRoute(`${at.pathname}${at.search}`);
  if (route.is === 'node') return route.ref;
  if (route.is === 'tree') {
    const on = route.query.get('on');
    return on || route.path === '/' ? null : route.path;
  }
  if (route.is !== 'app') return null;
  // Apps have what is open in the address, or behind `open`.
  const first = route.at.split('/')[0];
  return route.query.get('open') ?? (first ? `node:${first}` : null);
}

/** The name of a node, or how something in it begins, such as a message. */
async function nameIt(client: Client, to: string): Promise<{ address: string; name: string } | null> {
  const node = await client.ask('get', { ref: to.replace(/#.*$/, '') });
  const part = partOf(to);
  if (part.kind !== 'record') return { address: node.ref, name: titleOf(node.name) };
  const { record } = await client.ask('get_record', { ref: to } as Parameters<typeof client.ask<'get_record'>>[1]);
  const said = ['title', 'subject', 'text', 'name'].map((field) => record.fields[field]).find((one) => typeof one === 'string' && one.trim() !== '');
  const words = typeof said === 'string' ? [...plainly(said)] : [];
  return { address: refWith(node.ref, part), name: words.length === 0 ? titleOf(node.name) : `${words.slice(0, 60).join('').trim()}${words.length > 60 ? '\u2026' : ''}` };
}

/** What every browser draws. A photo in HEIC stays a card. */
const PICTURE = /\.(?:png|jpe?g|gif|webp|avif|svg|bmp)$/i;

/** A node inside a text. A picture is the picture, and anything else a card. */
export function NodeCard({ address, words }: { address: string; words: string }) {
  const { data } = useNode(isRef(address) ? address : null);
  const client = useClient();
  /** It could not be loaded, such as without a connection. */
  const [lost, setLost] = useState(false);
  const { leadOf, nameOf } = useKinds();
  const way = useWay();
  if (isRef(address) && PICTURE.test(data?.name ?? words) && !lost) {
    return (
      <Canvas reason="A picture in the middle of a text" label={words}>
        <img
          src={client.wire.address({ ref: address })} alt={words} draggable={false} data-embed-name="" style={{ display: 'block', maxWidth: '100%', maxHeight: 520, borderRadius: 'inherit' }}
          onError={() => setLost(true)} onDoubleClick={() => go(way(address, data?.kind))}
        />
      </Canvas>
    );
  }
  return <List label={words} rows={[{ id: address, name: data?.name ?? words, note: data ? nameOf(data) : undefined, to: way(address, data?.kind), ...(data && leadOf(data)) }]} />;
}
