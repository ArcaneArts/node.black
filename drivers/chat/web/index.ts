// What chat brings to the screen: channels, and conversations between a few
// people, which are the same page, and the Chat app with all of them.

import { driver, type KindWeb } from '@node-black/app';
import { Hash, MessageCircle, MessagesSquare } from 'lucide-react';
import { useNames } from './src/called.ts';
import { give } from './src/given.ts';
import { isNew, newIn } from './src/list.ts';

const now: KindWeb['now'] = (status) => {
  const { calls, unread } = newIn(status, false);
  if (calls > 0) return { tone: 'attention', text: calls === 1 ? 'Mentions you' : `Mentions you ${calls} times` };
  return unread > 0 ? { tone: 'quiet', text: `${unread} new` } : undefined;
};
const screen: KindWeb['screen'] = () => import('./src/channel.tsx');
const quick: KindWeb['quick'] = () => import('./src/quick-look.tsx');

export default driver({
  id: 'chat',
  kinds: {
    channel: { icon: Hash, screen, quick, now, adds: { label: 'Channel', name: 'talk' }, menu: ['topic', 'bring_in'] },
    direct: { icon: MessageCircle, screen, quick, now, useNames, menu: ['topic'] },
  },
  apps: [{
    id: 'chat',
    name: 'Chat',
    icon: MessagesSquare,
    // Mail has messages too, so what is counted are only the kinds above.
    finds: { shape: 'messages' },
    screen: () => import('./src/app.tsx'),
    takes: give,
    // How many messages mean this person, or else in how many places there is
    // something new.
    count: (all) => {
      const each = all.filter(({ node }) => node.kind === 'channel' || node.kind === 'direct').map(({ node, status }) => newIn(status, node.kind === 'direct'));
      const calls = each.reduce((sum, one) => sum + one.calls, 0);
      return calls > 0 ? { count: calls, loud: true } : { count: each.filter(isNew).length };
    },
  }],
});
