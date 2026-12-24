// The shape of the made-up data. It follows docs/DESIGN.md, and nothing reads
// a real server.

export type Level = 'read' | 'write' | 'admin';

/** Where a thing is, from this device's point of view. */
export type Sync = 'online' | 'here' | 'always';

export type Kind =
  | 'folder'
  | 'picture'
  | 'markdown'
  | 'text'
  | 'pdf'
  | 'repository'
  | 'calendar'
  | 'event'
  | 'inbox'
  | 'message'
  | 'person'
  | 'avatar';

/** Something going on right now. The only place color is allowed. */
export type Live =
  | { tone: 'moving'; text: string; progress: number }
  | {
      tone: 'trouble' | 'attention' | 'quiet';
      text: string;
      /** It is about what someone is doing this moment, so it is unknown
       * without a connection. */
      person?: true;
    };

export interface Item {
  id: string;
  name: string;
  kind: Kind;
  parent: string | null;
  bytes: number;
  /** Who changed it last, and when. */
  by: string;
  at: number;
  sync: Sync;
  live?: Live;
  /** Picks the drawing for a picture. */
  seed?: number;
  /** The words in a text file. */
  body?: string;
  /** The latest few things inside something that is not a folder. */
  inside?: { title: string; note: string; tone?: Live['tone'] }[];
  /** You can see its name and nothing else. */
  closed?: true;
}

/** One line of a list of who has access. */
export interface Share {
  on: string;
  who: string;
  level: Level;
  onlyThis?: true;
  until?: number;
}

export interface User {
  id: string;
  name: string;
  /** A person, or an avatar: an account for an AI. */
  is: 'person' | 'avatar';
  /** Set while they are looking at something. */
  now?: string;
}

/** One line of the activity list. */
export interface Happened {
  on: string;
  who: string;
  through?: string;
  did: string;
  at: number;
}

declare module 'react' {
  interface CSSProperties {
    [custom: `--${string}`]: string | number | undefined;
  }
}
