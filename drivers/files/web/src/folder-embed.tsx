// A folder in the middle of a text: what is in it, as a list. A folder in an
// archive is the same.

import { type KindEmbed, type OfNode, useAddress, useKinds, useOfNode, useWay } from '@node-black/app';
import { type Entry, partOf, useInside } from '@node-black/client';
import { count, Embed, List, Loading, size, Text } from '@node-black/ui';

/** So many are named, and the folder says the rest. */
const MOST = 8;
const names = new Intl.Collator('en', { numeric: true, sensitivity: 'base' });

export default function FolderEmbed({ node }: KindEmbed) {
  return <Contents of={useOfNode(node)} folder={node.ref} />;
}

export function Contents({ of, folder, holder }: {
  of: OfNode;
  /** What to list. */
  folder: string;
  /** The archive it is in. */
  holder?: Entry | undefined;
}) {
  const { items, more, loading, error } = useInside(folder);
  const { leadOf, nameOf } = useKinds();
  const address = useAddress();
  const way = useWay();
  // Nobody is told here that there is something they cannot open.
  const open = items.filter((one) => one.level !== null).toSorted((a, b) => Number(b.holds_nodes) - Number(a.holds_nodes) || names.compare(a.name, b.name));
  const left = open.length - MOST;
  return (
    <Embed {...of} note={loading ? undefined : more ? `more than ${open.length.toLocaleString('en')} things` : count(open.length, 'thing')}>
      {error ? <Text quiet>It cannot be shown here.</Text> : loading ? <Loading /> : open.length === 0 ? <Text quiet>Nothing is in it.</Text> : (
        <>
          <List label={of.name} rows={open.slice(0, MOST).map((one) => ({ id: one.ref, name: one.name, ...leadOf(one), note: one.bytes ? size(one.bytes) : nameOf(one), to: holder ? address(holder, { at: partOf(one.ref) }) : way(one.ref, one.kind) }))} />
          {(left > 0 || more) && <Text quiet small>{more ? 'And more.' : `And ${left.toLocaleString('en')} more.`}</Text>}
        </>
      )}
    </Embed>
  );
}
