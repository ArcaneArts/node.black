// What a connected folder brings to the screen. What is in it are ordinary files
// and folders, so this only connects it and changes how.

import { driver } from '@node-black/app';
import { Server, Settings2 } from 'lucide-react';
import { askChange, askConnect } from './src/connect.tsx';

const change = { label: 'Connection', does: askChange };

export default driver({
  id: 'elsewhere',
  kinds: {
    elsewhere: {
      icon: Server,
      adds: { label: 'Folder on another server', does: askConnect },
      acts: [{ id: 'elsewhere.connection', icon: Settings2, not: (on) => (on.level === 'admin' ? undefined : 'Needs Admin'), ...change }],
      fix: change,
    },
  },
});
