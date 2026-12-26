// What forms bring to the screen: the form with its answers and questions, and the
// page for somebody who only has a link to it. Forms have no app of their own.

import { driver } from '@node-black/app';
import { ClipboardCheck, ClipboardList } from 'lucide-react';

export default driver({
  id: 'form',
  kinds: {
    form: {
      icon: ClipboardList,
      screen: () => import('./src/screen.tsx'),
      quick: () => import('./src/quick-look.tsx'),
      opened: { screen: () => import('./src/opened.tsx'), room: () => 'reading', saves: false, says: 'Anybody who has the link can fill it in, without signing in. Nobody sees an answer there but their own.' },
      now: (status) => {
        const count = status.stats.find((one) => one.id === 'answers')?.count ?? 0;
        return count > 0 ? { tone: 'quiet', text: count === 1 ? '1 answer' : `${count.toLocaleString('en')} answers` } : undefined;
      },
      adds: { label: 'Form', name: 'new form' },
      // Each has a better place on its page.
      menu: [],
    },
    /** An answer, where it is listed below its form in the tree. */
    answer: { icon: ClipboardCheck, quick: () => import('./src/answer-quick.tsx') },
  },
});
