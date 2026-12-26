// The phone, for the pages: notices, reminders, sharing, and what arrives from outside. In a
// browser and on a computer most of this does nothing, and says so.

import type { Worn } from '@node-black/ui';
import { addPluginListener, invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

export interface About {
  name: string;
  version: string;
  /** The one app that this is. The main app has none. */
  only: string | null;
  system: 'ios' | 'android' | 'macos' | 'windows' | 'linux';
  debug: boolean;
  sqlite: string;
  /** When the phone last let us work in the background, newest last. */
  looked: { at: number; why: 'left' | 'regular'; took: number }[];
}

export const about = () => invoke<About>('about');
export const isPhone = (here: About) => here.system === 'ios' || here.system === 'android';

export interface Reminder {
  /** Setting one with the same name replaces it. */
  id: string;
  /** Milliseconds since 1970. A moment, and not a time on a clock. */
  at: number;
  title: string;
  body?: string;
  /** Where a tap goes, as an address of the app: `/node/k29x`. */
  link?: string;
}

/** A file from another app. Rust has it, under a name like the ones `hand` gives. */
export interface SharedFile {
  handed: string;
  name: string;
  type: string | null;
  size: number;
}
export interface Shared {
  text: string | null;
  title: string | null;
  files: SharedFile[];
}
export interface Arrived {
  /** An address of the app, such as `/node/k29x`, or a whole one if the link names a server. */
  link: string | null;
  shared: Shared[];
}

type May = 'yes' | 'no' | 'ask';
const ask = <T>(what: string, input: Record<string, unknown> = {}) => invoke<T>(`plugin:nbk-phone|${what}`, input);

export const phone = {
  /** The colors of the page: dark, light, or like the system, and what is behind it. The phone
   * remembers them, and has them on before the page is there the next time. */
  look: ({ brightness, edge, sheet }: Pick<Worn, 'brightness' | 'edge' | 'sheet'>) => ask<void>('look', { dark: brightness === null ? null : brightness === 'dark', edge, sheet }),
  mayTell: () => ask<{ may: May }>('may_tell').then((it) => it.may),
  /** Shows the system's question, once. After that the answer is in the settings of the phone. */
  askToTell: () => ask<{ may: May }>('ask_to_tell').then((it) => it.may),
  /** A notice now. */
  tell: (one: Omit<Reminder, 'at'>) => ask<void>('tell', one),
  /** These are all the reminders from now on. */
  remind: (all: readonly Reminder[]) => ask<void>('remind', { all }),
  /** The number on the icon. Nothing for 0. */
  badge: (count: number) => ask<void>('badge', { count }),
  /** Opens a link that belongs to another app, and says whether there is one. */
  leave: (link: string) => ask<{ went: boolean }>('leave', { link }).then((it) => it.went),
  /** Until this is off, the phone shows nothing of the app in its list of open ones. */
  cover: (on: boolean) => ask<void>('cover', { on }),
  /** Copies something that the clipboard forgets after so long. */
  copySecret: (text: string, seconds: number) => ask<void>('copy_secret', { text, seconds }),
  /** What is really waiting in the phone. */
  reminders: () => ask<{ waiting: { id: string; title: string; at: number }[]; all: number }>('reminders'),
  /** The share sheet. Says whether somebody went through with it, where the phone tells. */
  share: ({ files = [], ...what }: { text?: string; url?: string; files?: { handed: string; name: string }[] }) =>
    invoke<boolean>('share', { ...what, files: files.map((one) => [one.handed, one.name]) }),
};

/** What came in since we last asked: a link, a tapped notice, something from another app. */
async function take(): Promise<Arrived> {
  const { link, shared } = await invoke<Arrived>('arrived');
  // nodeblack:https://files.example.org/node/k29x says which server it means.
  const other = /^[a-z-]+:(https?:\/\/.*)$/.exec(link ?? '')?.[1];
  if (other) return { link: other, shared };
  // nbk-main:/node/k29x and nbk-main://node/k29x are the same place.
  const at = link?.replace(/^[a-z-]+:\/*/, '/');
  // The extension of the iPhone opens the app with this one, only to wake it.
  return { link: at && at !== '/arrived' ? at : null, shared };
}

/** Hears of everything that arrives, also of what started the app. */
export async function onArrived(here: About, hear: (what: Arrived) => void): Promise<void> {
  const look = async () => {
    const what = await take();
    if (what.link || what.shared.length > 0) hear(what);
  };
  await listen('arrived', () => void look());
  if (isPhone(here)) await addPluginListener('nbk-phone', 'arrived', () => void look());
  await look();
}
