// What automations bring to the screen.

import { driver } from '@node-black/app';
import { Workflow } from 'lucide-react';

export default driver({
  id: 'automation',
  kinds: {
    automation: {
      icon: Workflow,
      screen: () => import('./src/screen.tsx'),
      quick: () => import('./src/quick-look.tsx'),
      adds: { label: 'Automation', name: 'new automation' },
      // The page has better buttons for all of them.
      menu: [],
    },
  },
});
