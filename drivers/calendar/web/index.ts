import { driver } from '@node-black/app';
import { nodeOf, partOf, refOf } from '@node-black/client';
import { CalendarDays } from 'lucide-react';
import { useCalendars } from './src/beside.ts';
import { postOf } from './src/post.ts';

export default driver({
  id: 'calendar',
  kinds: {
    calendar: {
      icon: CalendarDays,
      look: () => import('./src/look.tsx'),
      quick: () => import('./src/quick-look.tsx'),
      adds: { label: 'Calendar', name: 'new calendar' },
      menu: ['add', 'quick_add', 'look_like', 'remind_all', 'receive', 'subscribe', 'unsubscribe'],
      now: ({ stats }) => {
        const waiting = stats.find((one) => one.id === 'waiting')?.count ?? 0;
        return waiting > 0 ? { tone: 'attention', text: `${waiting} to send` } : undefined;
      },
    },
  },
  // A file stays a file. Its page shows what is in it.
  files: { 'ics ical ifb': () => import('./src/file.tsx') },
  brought: { fits: (text) => postOf(text) !== null, body: () => import('./src/invited.tsx') },
  apps: [{
    id: 'calendar',
    name: 'Calendar',
    icon: CalendarDays,
    // Also what other drivers have with a date, such as rows of a table.
    finds: { shape: 'events' },
    screen: () => import('./src/app.tsx'),
    beside: {
      which: 'all', useThese: useCalendars,
      // The next one is shown at the same week.
      stays: (at) => at,
      // Whoever came for one event sees it among all the others.
      at: ({ open }) => (open !== undefined && partOf(open).kind === 'node' ? refOf(nodeOf(open)) : undefined),
    },
  }],
});
