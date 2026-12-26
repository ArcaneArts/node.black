// What tables bring to the screen.

import { driver } from '@node-black/app';
import { Table2 } from 'lucide-react';
import { newTable } from './src/make.tsx';

export default driver({
  id: 'table',
  kinds: {
    table: {
      icon: Table2,
      screen: () => import('./src/screen.tsx'),
      quick: () => import('./src/quick-look.tsx'),
      // Each of its actions has a better place on its own screens: in the
      // sliders beside the views, in the head of a column, on a row.
      menu: [],
      adds: { label: 'Table', does: newTable },
    },
  },
  apps: [{ id: 'tables', name: 'Tables', icon: Table2, finds: { kind: 'table' }, screen: () => import('./src/app.tsx'), beside: { which: 'lately' } }],
});
