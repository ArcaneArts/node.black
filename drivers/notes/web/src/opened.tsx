// A note, for somebody who only has a link: the page, and nothing about whose it
// is.

import { OpenedText } from '@node-black/app';
import type { Entry } from '@node-black/client';
import { Nothing } from '@node-black/ui';

export default function OpenedNote({ node }: { node: Entry }) {
  return <OpenedText node={node} what="page" not={(why) => <Nothing title={why} />} />;
}
