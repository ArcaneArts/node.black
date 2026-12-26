// What mail brings to the screen: an inbox in the tree, and the Mail app, which
// shows every inbox somebody can open.

import { driver } from '@node-black/app';
import type { Status } from '@node-black/client';
import { Inbox, Mail } from 'lucide-react';

const stat = (status: Status, id: string): number => status.stats.find((one) => one.id === id)?.count ?? 0;

export default driver({
  id: 'mail',
  kinds: {
    inbox: {
      icon: Inbox,
      look: () => import('./src/look.tsx'),
      quick: () => import('./src/quick-look.tsx'),
      now: (status) => (stat(status, 'unread') > 0 ? { tone: 'quiet', text: `${stat(status, 'unread')} unread` } : undefined),
      adds: { label: 'Inbox', does: (folder) => { void import('./src/connect.tsx').then(({ askAddress }) => askAddress({ folder })); } },
      menu: ['connect', 'check_now', 'disconnect'],
    },
  },
  // A letter somebody saved. The files driver takes it apart.
  files: { eml: () => import('./src/file.tsx') },
  apps: [{
    id: 'mail',
    name: 'Mail',
    icon: Mail,
    finds: { kind: 'inbox' },
    seeks: true,
    screen: () => import('./src/app.tsx'),
    count: (all) => ({ count: all.reduce((sum, { status }) => sum + stat(status, 'unread'), 0) }),
    // Sent mail stays sent mail in the next inbox. A folder is only in one of them,
    // and so is the conversation that is open.
    beside: { which: 'all', stays: (at) => { const [view = ''] = at.split('/'); return view.startsWith('in:') ? '' : view; } },
  }],
});
