// What tables bring to the screen.

import { driver } from '@node-black/app';
import { Table2 } from 'lucide-react';

export default driver({
  id: 'table',
  kinds: {
    table: {
      icon: Table2,
      screen: () => import('./src/screen.tsx'),
      adds: { label: 'Table', name: 'new table' },
      // The screen has all of it, where it belongs.
      menu: [],
    },
  },
});
