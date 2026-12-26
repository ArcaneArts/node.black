import { type KindQuick, TextQuick, useLooked } from '@node-black/app';
import { useNaming } from './naming.ts';

/** A note, to read and to write in, without going to its page. */
export default function NoteQuick({ node }: KindQuick) {
  const name = useNaming(node);
  useLooked(node.ref);
  return <TextQuick node={node} what="page" onText={name} />;
}
