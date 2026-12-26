// What a vault brings to the screen. It has no look beside a list, no picture and
// no number: what a locked one shows is its name.

import { driver } from '@node-black/app';
import { KeyRound, Vault } from 'lucide-react';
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
  apps: [{
    id: 'vaults', name: 'Vaults', icon: Vault, finds: { kind: 'vault' }, screen: () => import('./src/app.tsx'),
    // Only in the browser. The search of the server has nothing of a vault, so the
    // list does not offer to look everywhere with words that may be the name of an
    // entry.
    seeks: true,
    // Their names, which whoever can open them reads anywhere. Nothing of what is in
    // them, and no number.
    beside: { which: 'all' },
  }],
});
