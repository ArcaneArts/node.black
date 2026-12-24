import { type Entry, useAsk, useClient } from '@node-black/client';
import { useKinds } from '@node-black/app';
import { Look, Prose } from '@node-black/ui';
import { isPicture } from '../index.ts';

const TEXT = /\.(md|txt|rs|ts|tsx|js|py|go|toml|json|ya?ml|css|sh|csv|log)$/i;

/** A file, small enough to recognize it. */
export default function FileLook({ node }: { node: Entry }) {
  const client = useClient();
  const { leadOf } = useKinds();
  const reads = TEXT.test(node.name);
  // The beginning is enough to recognize it.
  const { data } = useAsk('read', reads ? { ref: node.ref, to: 2000 } : null);
  if (isPicture(node.name)) return <Look of={{ as: 'picture', picture: client.wire.address({ ref: node.ref }) }} />;
  if (reads && data?.text) return <Look of={/\.(md|txt)$/i.test(node.name) ? { as: 'page', page: <Prose text={data.text} /> } : { as: 'code', text: data.text }} />;
  return <Look of={{ as: 'nothing' }} lead={leadOf(node)} />;
}
