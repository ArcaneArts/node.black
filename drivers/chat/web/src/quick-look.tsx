// The last messages of a channel. Looking at them does not read them: how far
// somebody has read is only said by the page.

import { go, type KindQuick, useAddress } from '@node-black/app';
import { Loading, Nothing, QuickPage, Thread } from '@node-black/ui';
import { MessageSquare } from 'lucide-react';
import { useLines } from './lines.tsx';
import { useTalk } from './talk.ts';

const NONE = [] as const;

export default function ChannelQuick({ node }: KindQuick) {
  const address = useAddress();
  const talk = useTalk(node.ref, 'end');
  const lines = useLines(node, talk, NONE, false);
  if (talk.error) return <QuickPage><Nothing title="It cannot be shown right now">{talk.error.message}</Nothing></QuickPage>;
  if (talk.loading) return <QuickPage><Loading /></QuickPage>;
  if (lines.length === 0) return <QuickPage><Nothing icon={MessageSquare} title="Nobody has said anything yet" /></QuickPage>;
  return (
    <QuickPage>
      <Thread label={`Messages in ${node.name}`} messages={lines} acts={NONE} onOlder={talk.older} onNewer={talk.newer} onEnd={talk.toEnd} onReplies={(line) => go(address(node, { query: `thread=${encodeURIComponent(line.id)}` }))} />
    </QuickPage>
  );
}
