// What a vault brings to the screen. It has no look beside a list, no picture and
// no number: what a locked one shows is its name.

import { driver } from '@node-black/app';
import { KeyRound } from 'lucide-react';
import { newVault } from './src/make.tsx';

export default driver({
  id: 'vault',
  kinds: {
    vault: {
      icon: KeyRound,
      screen: () => import('./src/screen.tsx'),
      quick: () => import('./src/quick-look.tsx'),
      // Its page does all of it, once it is open.
      menu: [],
      adds: { label: 'Vault', does: newVault },
    },
  },
});
