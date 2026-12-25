import { createContext, useContext, useSyncExternalStore } from 'react';

/** Below this a window is laid out like a phone, whatever it runs on. */
export const PHONE = '(max-width: 699px)';
/** From here there is room for a panel beside the page. */
const ROOMY = 1080;
/** What a list beside the page takes away from that. */
export const Taken = createContext(0);
export const CALM = '(prefers-reduced-motion: reduce)';

export function useMedia(query: string): boolean {
  return useSyncExternalStore(
    (tell) => {
      const media = matchMedia(query);
      media.addEventListener('change', tell);
      return () => media.removeEventListener('change', tell);
    },
    () => matchMedia(query).matches,
  );
}

export type Width = 'phone' | 'tablet' | 'desktop';

/** How the window is laid out right now. `more` is what a screen needs on top of
 * the usual, such as for a bar with many buttons. */
export function useWidth(more = 0): Width {
  const phone = useMedia(PHONE);
  const roomy = useMedia(`(min-width: ${ROOMY + useContext(Taken) + more}px)`);
  return phone ? 'phone' : roomy ? 'desktop' : 'tablet';
}

export const isCalm = (): boolean => matchMedia(CALM).matches;
