// Runs before anything is drawn, so that a page never appears in other colors
// first. `vite.ts` builds it into one plain script. Another window of the same
// app, such as that of the tray, hears here that they changed.

import { KEPT, kept, wear } from './src/wear.ts';

const now = () => wear(kept()?.worn ?? null);
now();
// The bars of the browser are described further down in the page.
document.addEventListener('DOMContentLoaded', now, { once: true });
addEventListener('storage', (e) => { if (e.key === KEPT || e.key === null) now(); });
