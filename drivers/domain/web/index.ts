// What domains bring to the screen: the page of one, with its records and with
// everything it takes until the world finds it.

import { driver } from '@node-black/app';
import type { Status } from '@node-black/client';
import { Globe } from 'lucide-react';
import { newDomain } from './src/make.tsx';

const stat = (status: Status, id: string): number | undefined => status.stats.find((one) => one.id === id)?.count;

export default driver({
  id: 'domain',
  kinds: {
    domain: {
      icon: Globe,
      screen: () => import('./src/screen.tsx'),
      look: () => import('./src/look.tsx'),
      quick: () => import('./src/quick-look.tsx'),
      now: (status) => { const days = stat(status, 'days'); return days !== undefined && days <= 60 ? { tone: 'quiet', text: days === 1 ? 'One day left' : `${days} days left` } : undefined; },
      // The rest has a place on its page.
      menu: ['bring_in', 'fetch_now'],
      adds: { label: 'Domain', does: newDomain },
    },
  },
});
