// What the window of the tray hears from Rust, and what it can ask for. The types are those of
// `apps/desktop/src/tray.rs`. In a browser there is no Rust, and a scene takes its place.

import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

/** Something to do. It comes from Rust and goes back as it came. */
export type Does = { do: string } & Record<string, unknown>;

export interface Need {
  id: string;
  name: string;
  why: string;
  /** Does not go on without this person. Otherwise it is only good to know. */
  asks: boolean;
  does: { label: string; does: Does }[];
}
export interface Moving {
  id: string;
  name: string;
  up: boolean;
  bytes: number;
  progress: number;
}
export interface Happened {
  node: string;
  name: string;
  did: string;
  at: number;
}
export interface Folder {
  id: number;
  name: string;
  place: string;
  path: string;
  node: string;
  /** Made by this app. Otherwise somebody had it before. */
  made: boolean;
  says: string | null;
  /** A repository that somebody took off this disk, although the folder around it is here. */
  gone: boolean;
}
export interface Tray {
  glance: 'signed_out' | 'paused' | 'stuck' | 'offline' | 'moving' | 'in_step';
  title: string;
  note: string | null;
  paused: boolean;
  /** When a pause ends by itself. */
  resumes: number | null;
  needs: Need[];
  moving: Moving[];
  more: number;
  lately: Happened[];
  folders: Folder[];
}
export interface Settings {
  /** Starts with the computer. */
  starts: boolean;
  /** Passing files straight to other computers in the same network. */
  near: {
    on: boolean;
    /** An Admin turned it off for everybody. */
    off_for_all: boolean;
    /** Where this computer listens for them right now, as addresses with a port. */
    listens: string[];
  };
}
export type Pause = 'hour' | 'morning' | 'open';

/** Everything the window can ask for. */
export interface Wire {
  tray: () => Promise<Tray>;
  /** Calls back whenever there is something new to show. */
  hear: (tell: (tray: Tray) => void) => void;
  settings: () => Promise<Settings>;
  /** Calls back whenever the settings are different, without anybody pressing something. */
  hearSettings: (tell: () => void) => void;
  starts: (on: boolean) => Promise<void>;
  /** Whether computers in the same network and this one pass files to each other. */
  direct: (on: boolean) => Promise<void>;
  /** For how long, or null to go on. */
  pause: (long: Pause | null) => Promise<void>;
  does: (what: Does) => Promise<void>;
  /** Asks for a folder and syncs it. */
  bring: () => Promise<void>;
  openApp: () => Promise<void>;
  /** The folder with everything that is always synced. */
  openFolder: () => Promise<void>;
  close: () => Promise<void>;
  quit: () => Promise<void>;
  /** How high the window has to be to show all of it. */
  fits: (height: number) => Promise<void>;
}

const ask = <T>(what: string, input: Record<string, unknown> = {}) => invoke<T>(`plugin:desktop|${what}`, input);

const rust: Wire = {
  tray: () => ask('now'),
  hear: (tell) => void listen<Tray>('desktop://tray', (event) => tell(event.payload)),
  settings: () => ask('settings'),
  hearSettings: (tell) => void listen('desktop://settings', () => tell()),
  starts: (on) => ask('starts', { on }),
  direct: (on) => ask('direct', { on }),
  pause: (long) => ask('pause', { long }),
  does: (what) => ask('does', { what }),
  bring: () => ask('bring'),
  openApp: () => ask('open_app'),
  openFolder: () => ask('open_folder'),
  close: () => ask('close'),
  quit: () => ask('quit'),
  fits: (height) => ask('fits', { height }),
};

/** A scene in place of Rust: `?scene=stuck`. What was asked for is kept in `window.asked`, for the
 * checks. */
async function standIn(): Promise<Wire> {
  const { default: scenes } = await import('./scenes.json');
  const which = new URLSearchParams(location.search).get('scene') ?? 'in-step';
  const all = scenes as unknown as Record<string, Tray>;
  let tray = structuredClone(all[which] ?? all['in-step']!);
  // They count from now, because a file cannot know when it is read.
  for (const one of tray.lately) one.at += Date.now();
  for (const one of [tray, all['paused']!]) if (one.resumes !== null) one.resumes += Date.now();
  const query = new URLSearchParams(location.search);
  const near = { on: true, off_for_all: query.has('all-off'), listens: query.has('near') ? ['192.168.1.20:4746'] : [] as string[] };
  let settings: Settings = { starts: false, near };
  const asked: unknown[] = [];
  const tells = new Set<(tray: Tray) => void>();
  const change = (next: Partial<Tray>) => { tray = { ...tray, ...next }; for (const tell of tells) tell(tray); };
  Object.assign(window, { asked, change });
  const note = (...what: unknown[]) => void asked.push(what);
  return {
    tray: async () => tray,
    hear: (tell) => void tells.add(tell),
    settings: async () => settings,
    hearSettings: () => {},
    starts: async (on) => { settings = { ...settings, starts: on }; note('starts', on); },
    direct: async (on) => { settings = { ...settings, near: { ...near, on, listens: on ? near.listens : [] } }; note('direct', on); },
    pause: async (long) => { note('pause', long); change(long ? { ...all['paused']!, lately: tray.lately } : { ...all['in-step']!, lately: tray.lately }); },
    does: async (what) => { note('does', what); change({ needs: tray.needs.filter((need) => !need.does.some((one) => one.does === what)) }); },
    bring: async () => note('bring'),
    openApp: async () => note('openApp'),
    openFolder: async () => note('openFolder'),
    close: async () => note('close'),
    quit: async () => note('quit'),
    fits: async (height) => { Object.assign(window, { fits: height }); },
  };
}

export const connect = async (): Promise<Wire> => (isTauri() ? rust : standIn());
