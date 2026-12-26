// What small apps bring to the screen: the page that opens one.

import { driver } from '@node-black/app';
import { AppWindow } from 'lucide-react';

export default driver({
  id: 'applet',
  kinds: {
    applet: {
      icon: AppWindow,
      screen: () => import('./src/page/screen.tsx'),
      quick: () => import('./src/page/quick-look.tsx'),
      adds: { label: 'App', name: 'new app.applet' },
      // They are there for an AI, which cannot see the page.
      menu: [],
    },
  },
});
