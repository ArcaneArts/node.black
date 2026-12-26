// What notes bring to the screen: the page of a note, and the Notes app, which
// shows every note somebody can open, wherever it is.

import { driver } from '@node-black/app';
import type { Status } from '@node-black/client';
import { NotebookPen, NotebookText } from 'lucide-react';

const open = (status: Status): number => status.stats.find((one) => one.id === 'open')?.count ?? 0;

export default driver({
  id: 'notes',
  kinds: {
    note: {
      icon: NotebookText,
      screen: () => import('./src/note.tsx'),
      look: () => import('./src/look.tsx'),
      embed: () => import('./src/embed.tsx'),
      quick: () => import('./src/quick-look.tsx'),
      opened: { screen: () => import('./src/opened.tsx') },
      now: (status) => (open(status) > 0 ? { tone: 'quiet', text: `${open(status)} to do` } : undefined),
      adds: { label: 'Note', name: 'new note.md' },
      // For programs. A person types in the page.
      menu: [],
    },
  },
  apps: [{ id: 'notes', name: 'Notes', icon: NotebookPen, finds: { kind: 'note' }, seeks: true, screen: () => import('./src/app.tsx') }],
});

