// A text for somebody who only has a link. They read it, and nothing else: no
// comments, no versions, and no word about who wrote it.

import { type Entry, isRef, useAsk, useClient, useNode } from '@node-black/client';
import { TextEditor } from '@node-black/editor';
import { Canvas, EmbedEmpty, Go, Loading } from '@node-black/ui';
import { type ReactNode, useMemo } from 'react';
import { go } from '../route.ts';
import { pathFrom } from '../text.tsx';
import { useLetters } from '../text/letters.ts';
import { pathIn, toOpen } from './address.ts';
import { useOpen } from './context.ts';

export default function OpenedText({ node, what, not }: {
  node: Entry;
  what: 'page' | 'rich' | 'code' | 'plain';
  /** What to show if it is no text, or too long. */
  not: (why: string) => ReactNode;
}) {
  const client = useClient();
  const { link } = useOpen();
  const { data: answer, error } = useAsk('read', { ref: node.ref });
  const data = useLetters(what, node.ref, answer);
  const folder = pathIn(node).split('/').slice(0, -1).join('/') || '/';
  const show = useMemo(() => {
    const open = (to: { address: string } | { name: string }) => {
      if ('name' in to) return;
      const path = pathFrom(folder, to.address);
      if (/^(https?|mailto|tel):/i.test(to.address)) window.open(to.address, '_blank', 'noopener,noreferrer');
      else if (isRef(to.address)) void client.ask('get', { ref: to.address.replace(/#.*$/, '') }).then((one) => go(toOpen(link, pathIn(one))), () => {});
      else if (path) go(toOpen(link, path));
    };
    if (what === 'rich') return { kind: what, open };
    if (what !== 'page') return { kind: what, name: node.name };
    return {
      kind: what, open, find: async () => [], ours: () => null,
      // Pictures from other servers are not loaded: that tells them who reads.
      picture: (address: string) => {
        if (/^data:image\//i.test(address)) return address;
        const path = isRef(address) ? address : pathFrom(folder, address);
        return path && client.wire.address({ ref: path });
      },
    };
  }, [client, link, folder, what, node.name]);
  if (error) return not('It cannot be shown here.');
  if (!data) return <Loading as="page" />;
  if (data.text === null) return not('This is too long to show here.');
  if (data.text.trim() === '') return not('Nothing is written here yet.');
  const flows = what === 'page' || what === 'rich';
  return (
    <Canvas reason="Text is drawn by the editor package" label={node.name} tall={!flows}>
      <div style={{ height: flows ? undefined : '100%' }}><TextEditor id={node.ref} file={data.text} show={show} locked Card={Card} /></div>
    </Canvas>
  );
}

/** Something else in the middle of a text. If the link shows that too, there is a
 * way to it. */
function Card({ address }: { address: string; words: string }) {
  const { link } = useOpen();
  const { data } = useNode(isRef(address) ? address.replace(/#.*$/, '') : null);
  return data ? <Go to={toOpen(link, pathIn(data))}>{data.name}</Go> : <EmbedEmpty why="closed" />;
}
