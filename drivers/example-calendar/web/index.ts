// The smallest useful example of what a driver brings to the screen. Copy it,
// next to the driver itself.

import { driver } from '@node-black/app';
import { CalendarDays } from 'lucide-react';

export default driver({
  id: 'example_calendar',
  kinds: {
    example_calendar: {
      icon: CalendarDays,
      look: () => import('./src/look.tsx'),
      adds: { label: 'Example calendar', name: 'new calendar' },
    },
  },
  apps: [{
    id: 'example-calendar',
    name: 'Example calendar',
    icon: CalendarDays,
    // Any driver whose records are events is found, not only this one.
    finds: { shape: 'events' },
    screen: () => import('./src/app.tsx'),
  }],
});
