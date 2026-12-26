// Puts colors on the page, and remembers them on this device for the next start.
// `early.ts` does the same before anything is drawn. So nothing in here may need
// more than a page that is still loading, and nothing else may be imported.

import type { Worn } from './colors.ts';

/** Where they are kept, with whose they are. */
export const KEPT = 'colors';

export interface Kept {
  who: string;
  worn: Worn;
}

/** With nothing, the page looks as `base.css` says. */
export function wear(worn: Worn | null): void {
  const root = document.documentElement;
  const [light, dark] = [worn?.edge.light ?? '#fbfbfa', worn?.edge.dark ?? '#0e0e0f'];
  root.dataset['theme'] = worn?.brightness ?? 'system';
  root.toggleAttribute('data-contrast', worn?.contrast === true);
  // The style sheets come a moment later, together with the app.
  root.style.colorScheme = worn?.brightness ?? 'light dark';
  root.style.backgroundColor = `light-dark(${light}, ${dark})`;
  for (const name of [...root.style].filter((one) => one.startsWith('--') && !(worn && one in worn.all))) root.style.removeProperty(name);
  for (const [name, color] of Object.entries(worn?.all ?? {})) if (root.style.getPropertyValue(name) !== color) root.style.setProperty(name, color);
  // The bar of a browser on a phone.
  for (const meta of document.querySelectorAll<HTMLMetaElement>('meta[name="theme-color"]')) {
    const own = meta.media.includes('dark') ? 'dark' : 'light';
    meta.content = (worn?.brightness ?? own) === 'dark' ? dark : light;
  }
}

/** Whose colors this device has, and which. */
export function kept(): Kept | null {
  try {
    const it = JSON.parse(localStorage.getItem(KEPT) ?? 'null') as Partial<Kept> | null;
    return typeof it?.who === 'string' && typeof it.worn?.all === 'object' && typeof it.worn.edge === 'object' ? (it as Kept) : null;
  } catch {
    return null;
  }
}

/** For the next start. With nothing, they are forgotten, such as when somebody
 * signs out and another person may be next. */
export function keep(it: Kept | null): void {
  try {
    if (it) localStorage.setItem(KEPT, JSON.stringify(it));
    else localStorage.removeItem(KEPT);
  } catch { /* a private window */ }
}
