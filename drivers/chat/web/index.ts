// What chat brings to the screen: channels, and conversations between a few
// people. Both are the same page.

import { driver, type KindWeb } from '@node-black/app';
import { Hash, MessageCircle } from 'lucide-react';

const now: KindWeb['now'] = ({ stats }) => {
  const count = (id: string) => stats.find((one) => one.id === id)?.count ?? 0;
  const mentions = count('mentions');
  if (mentions > 0) return { tone: 'attention', text: mentions === 1 ? 'Mentions you' : `Mentions you ${mentions} times` };
  const unread = count('unread') + count('threads');
  return unread > 0 ? { tone: 'quiet', text: `${unread} new` } : undefined;
};
const screen: KindWeb['screen'] = () => import('./src/channel.tsx');

export default driver({
  id: 'chat',
  kinds: {
    channel: { icon: Hash, screen, now, adds: { label: 'Channel', name: 'talk' } },
    direct: { icon: MessageCircle, screen, now },
  },
});
