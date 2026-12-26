import type { LucideIcon } from 'lucide-react';

/** Any icon from `lucide-react`. Its size and color are not yours to choose. */
export type Icon = LucideIcon;

/** Where a thing is, from this device's point of view: only online, here
 * because it was used, or kept here until someone says otherwise. */
export type Sync = 'online' | 'here' | 'always';

/** Why something may have a color. `quiet` has none. */
export type Tone = 'quiet' | 'moving' | 'attention' | 'trouble' | 'someone';

/** Something going on right now. */
export interface Live {
  tone: Tone;
  text: string;
  /** From 0 to 1, while something is moving. */
  progress?: number | undefined;
  /** The name of the thing it is about, when that is somewhere inside. */
  from?: string | undefined;
}

export interface Person {
  id: string;
  name: string;
  /** Somebody with an avatar here, whether a person or an AI is behind it, or
   * somebody without one. */
  is: 'person' | 'stranger';
  /** Where a stranger can be reached. */
  address?: string | undefined;
  /** The address of their picture. */
  picture?: string | undefined;
}

/** Somebody without an avatar here, such as whoever sent a mail. Their name is what
 * they say it is. */
export interface Stranger {
  name: string;
  address?: string | undefined;
}
/** The ID of an avatar, or somebody without one. */
export type Who = string | Stranger;

/** The colors content may have, such as a calendar or a label. Give them out in
 * this order: neighbors stay apart for color-blind eyes. Always beside a name. */
export const TINTS = ['blue', 'orange', 'teal', 'yellow', 'pink', 'green', 'purple', 'red'] as const;
export type Tint = (typeof TINTS)[number];

/** A place on the screen, for a menu to open at. */
export interface At {
  x: number;
  y: number;
}

declare module 'react' {
  interface CSSProperties {
    [custom: `--${string}`]: string | number | undefined;
  }
}
