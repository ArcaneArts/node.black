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
      adds: { label: 'Table', does: newTable },
    },
  },
  apps: [{ id: 'tables', name: 'Tables', icon: Table2, finds: { kind: 'table' }, screen: () => import('./src/app.tsx') }],
});
