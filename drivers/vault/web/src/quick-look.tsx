import type { KindQuick } from '@node-black/app';
import { Nothing, QuickPage } from '@node-black/ui';
import { KeyRound } from 'lucide-react';

/** The name of a vault stands above this, and that is all of it that is shown outside
 * of its page. Also not how much is in it. See `docs/VAULT.md`. */
export default function VaultQuick(_: KindQuick) {
  return <QuickPage><Nothing icon={KeyRound} title="A vault is only shown on its page">Open it to see what is in it.</Nothing></QuickPage>;
}
