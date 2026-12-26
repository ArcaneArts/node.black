import { driver } from '@node-black/app';
import { CalendarDays } from 'lucide-react';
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
  }],
});
