// What components need from the app around them. A screen never sees this.

import { type ComponentType, createContext, type MouseEvent, type ReactNode, type Ref, useContext, useMemo } from 'react';
import { OURS } from './corner.ts';
import type { Lead } from './marks.tsx';
import type { Person, Who } from './types.ts';
import { type Clock, type Words, wordsFor } from './words.ts';

/** Something offered while a word is being typed: a person, a command. */
export interface Offer extends Lead {
  id: string;
  name: string;
  note?: string | undefined;
  /** What goes into the text. The name if left out. */
  text?: string | undefined;
  /** With one, it becomes a link, `[@Dana](node:dana)`, which survives a
   * rename. */
  address?: string | undefined;
}

export interface WritingHandle {
  focus: () => void;
  clear: () => void;
  put: (text: string) => void;
  /** Puts something else in the place of words that are there. */
  swap: (words: string, by: string) => void;
}

/** The place to write in, inside the bar that `Compose` draws. */
export interface WritingProps {
  label: string;
  /** Read only when it appears. Another `key` for another text. */
  start: string;
  enter: 'sends' | 'breaks';
  /** Writing begins above the text that is there, such as a signature. */
  above?: boolean | undefined;
  suggest?: Readonly<Record<string, (typed: string) => readonly Offer[]>> | undefined;
  /** Markdown, after every change. */
  onText: (text: string) => void;
  /** Enter, or Command+Enter with `breaks`. */
  onSend: () => void;
  onUp?: (() => void) | undefined;
  /** Pasted or dropped into the text. Missing when files are not wanted. */
  onFiles?: ((files: readonly File[]) => void) | undefined;
  ref?: Ref<WritingHandle>;
}

export interface Host extends Clock {
  /** The place to write in, from the editor. A plain field without it. */
  Writing?: ComponentType<WritingProps> | undefined;
  /** Draws what somebody wrote. `Prose` without it. */
  Said?: ComponentType<{ text: string }> | undefined;
  /** Goes to an address in the app. */
  go: (to: string) => void;
  /** For the arrow at the top. It gets where that leads, or nothing for the page
   * before. Left out, it goes there like any link. */
  back?: ((to?: string) => void) | undefined;
  /** Something lies over the page now, such as a quick look. Back takes it away with
   * `close`, and stays on the page. Returns what to call when it closed by itself. */
  over?: ((close: () => void) => () => void) | undefined;
  /** Turns an address in the app into one a browser can open. */
  href: (to: string) => string;
  person: (id: string) => Person;
  /** Who is looking. */
  me: string;
  /** What to call this device in a sentence, such as `this Mac`. */
  device: string;
}

const Context = createContext<Host | null>(null);

export function HostProvider({ host, children }: { host: Host; children: ReactNode }) {
  return <Context value={host}>{children}</Context>;
}

export function useHost(): Host {
  const host = useContext(Context);
  if (!host) throw new Error('Put <Ui host={…}> around the app');
  return host;
}

/** The clock of the app, for a screen that draws time itself, such as a
 * calendar: what time it is, in which zone, and whether hours go to 12. To
 * write a time in words use `useWords`. */
export function useClock(): { now: () => number; timeZone: string; hour12: boolean } {
  const { now, timeZone, hour12 } = useHost();
  return useMemo(() => {
    const own = new Intl.DateTimeFormat(undefined, { hour: 'numeric', timeZone }).resolvedOptions();
    return { now, timeZone: timeZone ?? own.timeZone, hour12: hour12 ?? own.hour12 ?? false };
  }, [now, timeZone, hour12]);
}

/** Times, said the way this person reads them. */
export function useWords(): Words {
  const { now, timeZone, hour12 } = useHost();
  return useMemo(() => wordsFor({ now, timeZone, hour12 }), [now, timeZone, hour12]);
}

/** Whoever it is. A stranger is never looked up, so somebody who calls
 * themselves `sam` does not get Sam's face. */
export function useWho(): (who: Who) => Person {
  const { person } = useHost();
  return (who) => (typeof who === 'string' ? person(who) : { id: '', name: who.name || who.address || 'Somebody', is: 'stranger', address: who.address });
}
export const usePerson = (who: Who): Person => useWho()(who);
/** The same for two that are the same, also when they were made twice. */
export const keyOf = (who: Who): string => (typeof who === 'string' ? who : `${who.address ?? ''} ${who.name}`);

type Leads = (to: string) => { href: string; onClick: (e: MouseEvent) => void };
/** What a link needs: a real address to copy or open in a new tab, and a click
 * that stays in the app. The browser does not show where it leads. */
export function useLink(): Leads {
  return useLinkWith(useHost().go, OURS);
}
/** The same for a link in what somebody wrote. There the browser says where one would
 * end up. */
export function useWrittenLink(): Leads {
  return useLinkWith(useHost().go);
}
/** The same for the arrow that leads back. */
export function useBack(anywhere: boolean): Leads {
  const { go, back } = useHost();
  return useLinkWith(back ? (to) => back(anywhere ? undefined : to) : go, OURS);
}
function useLinkWith(go: (to: string) => void, more: Partial<typeof OURS> = {}): Leads {
  const { href } = useHost();
  return (to) => ({
    ...more,
    href: href(to),
    onClick: (e) => {
      if (e.defaultPrevented || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
      e.preventDefault();
      go(to);
    },
  });
}
