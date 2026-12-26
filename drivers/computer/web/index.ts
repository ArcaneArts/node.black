// What computers bring to the screen: the page of one, and an app with all of them
// and everything that runs on them.

import { driver } from '@node-black/app';
import { Cpu, Monitor } from 'lucide-react';

export default driver({
  id: 'computer',
  kinds: {
    computer: {
      icon: Monitor,
      screen: () => import('./src/computer.tsx'),
      look: () => import('./src/look.tsx'),
      quick: () => import('./src/quick-look.tsx'),
      adds: { label: 'Computer', name: 'new computer' },
      // The page does it, where the tags are.
      menu: [],
    },
  },
  apps: [{ id: 'computers', name: 'Computers', icon: Cpu, finds: { shape: 'machines' }, screen: () => import('./src/app.tsx'), beside: { which: 'all' } }],
});
