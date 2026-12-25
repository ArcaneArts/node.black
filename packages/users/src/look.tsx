import { type Entry, nodeOf } from '@node-black/client';
import { Look } from '@node-black/ui';

export default function UserLook({ node }: { node: Entry }) {
  return <Look of={{ as: 'person', who: nodeOf(node.ref) }} />;
}
