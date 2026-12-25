// Icons for the kinds in the made-up organization whose drivers are still being
// built. Take a line out when its driver brings its own.

import { driver } from '@node-black/app';
import { CalendarDays, GitBranch, Inbox } from 'lucide-react';

export const madeUp = driver({
  id: 'made-up',
  kinds: {
    repository: { icon: GitBranch, screen: () => import('./made-up-repository.tsx') },
    calendar: { icon: CalendarDays },
    inbox: {
      icon: Inbox,
      now: ({ stats }) => {
        const unread = stats.find((one) => one.id === 'unread')?.count ?? 0;
        return unread > 0 ? { tone: 'quiet', text: `${unread} unread` } : undefined;
      },
    },
  },
});
