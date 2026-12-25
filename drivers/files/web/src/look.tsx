import { type Entry, useAsk } from '@node-black/client';
import { useKinds } from '@node-black/app';
import { Look, Prose } from '@node-black/ui';
import { variablesIn } from './env.ts';
import { isText, whatIs, writtenAs } from './what.ts';

/** A file, small enough to recognize it. */
export default function FileLook({ node }: { node: Entry }) {
  const { coverOf, leadOf } = useKinds();
  const what = whatIs(node.name);
  // Rich text is written with signs that nobody wants to see.
  const reads = (isText(what) && what !== 'rich') || (what === 'log' && writtenAs(node.name) !== undefined) || (what === 'grid' && writtenAs(node.name) !== undefined);
  // The beginning is enough to recognize it.
  const { data } = useAsk('read', reads || what === 'env' ? { ref: node.ref, to: 2000 } : null);
  const small = coverOf(node);
  if (small) return <Look of={{ as: 'picture', picture: small }} />;
  // Only the names. The page has the values, and hides them.
  const names = what === 'env' && data?.text ? variablesIn(data.text).slice(0, 8) : [];
  if (names.length > 0) return <Look of={{ as: 'inside', inside: names.map(({ id, name }) => ({ id, name, note: '••••••' })) }} />;
  if (reads && data?.text) return <Look of={what !== 'code' && what !== 'log' ? { as: 'page', page: <Prose text={data.text} /> } : { as: 'code', text: data.text }} />;
  return <Look of={{ as: 'nothing' }} lead={leadOf(node)} />;
}
