import { type Entry, useAsk } from '@node-black/client';
import { Look, Prose } from '@node-black/ui';

/** The beginning of a note, small enough to recognize it. */
export default function NoteLook({ node }: { node: Entry }) {
  const { data } = useAsk('read', { ref: node.ref, to: 2000 });
  return <Look of={data?.text ? { as: 'page', page: <Prose text={data.text.replace(/^---\r?\n[^]*?\r?\n---\r?\n/, '')} /> } : { as: 'nothing' }} />;
}
