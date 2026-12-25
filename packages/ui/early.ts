// Runs before anything is drawn, so that a page never appears in other colors
// first. `vite.ts` builds it into one plain script. Another window of the same
// app, such as that of the tray, hears here that they changed.
//
// It never puts on the colors of somebody who is not here. A page for people
// without an account has none. On a page from our server a cookie says who is
// signed in: the server sets it together with the page, so whoever was cut off
// meanwhile, or signed out, is not in it any more.

import { KEPT, kept, wear } from './src/wear.ts';

/** Filled in by `vite.ts`. */
declare const EARLY: { plain: readonly string[]; cookie: boolean };

function signedIn(): string | undefined {
  // As in `cookies.rs`. All ports of a computer share their cookies.
  const name = location.protocol === 'https:' ? '__Host-nbk_who' : location.port ? `nbk_who_${location.port}` : 'nbk_who';
  const found = document.cookie.split('; ').find((one) => one.startsWith(`${name}=`));
  return found && decodeURIComponent(found.slice(name.length + 1));
}

const now = () => {
  const it = EARLY.plain.includes(location.pathname.split('/')[1] ?? '') ? null : kept();
  wear(it && (!EARLY.cookie || signedIn() === it.who) ? it.worn : null);
};
now();
// The bars of the browser are described further down in the page.
document.addEventListener('DOMContentLoaded', now, { once: true });
addEventListener('storage', (e) => { if (e.key === KEPT || e.key === null) now(); });
