// An inbox beside a list in the tree: the newest conversations.

import { type Entry, useRecords } from '@node-black/client';
import { Look, useWords } from '@node-black/ui';
import { namesOf, talkOf } from './model.ts';

export default function InboxLook({ node }: { node: Entry }) {
  const { ago } = useWords();
  const { records } = useRecords(node.ref, { kind: 'thread', only: [{ field: 'inbox', is: 'there', value: null }], sort: [{ field: 'inbox', down: true }], limit: 6 });
  return <Look of={{ as: 'inside', inside: records.map((one) => talkOf(node, one)).map((one) => ({ name: one.subject, note: `${namesOf(one)}, ${ago(one.at)}` })) }} />;
}
