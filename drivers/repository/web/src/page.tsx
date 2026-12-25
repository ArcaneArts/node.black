// A Markdown file of a repository as a page. Links and pictures in it lead into
// the same version of the repository.

import { go, NodeEmbed, textHosts, toRef } from '@node-black/app';
import { type Entry, isRef, refInto, useClient } from '@node-black/client';
import { TextEditor } from '@node-black/editor';
import { Canvas } from '@node-black/ui';
import { useMemo } from 'react';
import { inside, type Place, pathOf } from './data.ts';
import { usePlaces } from './places.ts';

export function Page({ node, place, text }: { node: Entry; place: Place; text: string }) {
  const client = useClient();
  const { to } = usePlaces(node);
  const show = useMemo(() => {
    const hosts = textHosts(client);
    return {
      kind: 'page' as const,
      open: (link: { address: string } | { name: string }) => {
        const path = 'address' in link ? inside(place.path, link.address) : link.name;
        if ('address' in link && isRef(link.address)) go(toRef(link.address));
        else if (path === null) hosts.open?.(link as Parameters<NonNullable<typeof hosts.open>>[0]);
        else go(to({ name: place.name, path }));
      },
      // Pictures from other servers are not loaded: that tells them who reads.
      picture: (address: string) => {
        const path = inside(place.path, address);
        return path ? client.wire.address({ ref: refInto(node.ref, `${place.name}/${path}`) }) : (hosts.picture?.(address) ?? null);
      },
    };
  }, [client, node.ref, place.name, place.path, to]);
  return (
    <Canvas reason="A page as it looks when it is done" label={place.path}>
      <TextEditor id={`${node.ref}/${pathOf(place)}`} file={text} show={show} locked Card={NodeEmbed} />
    </Canvas>
  );
}
