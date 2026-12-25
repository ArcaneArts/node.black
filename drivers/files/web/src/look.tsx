import { type Entry, useAsk, useClient } from '@node-black/client';
import { useKinds } from '@node-black/app';
import { Look, Prose } from '@node-black/ui';
import { isText, whatIs } from './what.ts';

/** A file, small enough to recognize it. */
export default function FileLook({ node }: { node: Entry }) {
  const client = useClient();
  const { leadOf } = useKinds();
  const what = whatIs(node.name);
  const reads = isText(what);
  // The beginning is enough to recognize it.
  const { data } = useAsk('read', reads ? { ref: node.ref, to: 2000 } : null);
  if (what === 'picture') return <Look of={{ as: 'picture', picture: client.wire.address({ ref: node.ref }) }} />;
  if (reads && data?.text) return <Look of={what !== 'code' ? { as: 'page', page: <Prose text={data.text} /> } : { as: 'code', text: data.text }} />;
  return <Look of={{ as: 'nothing' }} lead={leadOf(node)} />;
}
