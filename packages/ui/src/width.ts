import { useSyncExternalStore } from 'react';

/** Below this a window is laid out like a phone, whatever it runs on. */
export const PHONE = '(max-width: 699px)';
/** From here there is room for a panel beside the page. */
export const ROOMY = '(min-width: 1080px)';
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

/** How the window is laid out right now. */
export function useWidth(): Width {
  const phone = useMedia(PHONE);
  const roomy = useMedia(ROOMY);
  return phone ? 'phone' : roomy ? 'desktop' : 'tablet';
}

export const isCalm = (): boolean => matchMedia(CALM).matches;
