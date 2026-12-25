// What the editor asks of the program around it. It knows nothing about nodes,
// servers or addresses.

import { Facet } from '@codemirror/state';

export interface Found {
  /** Where the link goes, such as "node:k29x". */
  address: string;
  name: string;
  /** Where it is, or what it is. Shown small. */
  about?: string;
  person?: boolean;
  /** It is not there yet. Makes it when somebody chooses it, and says where it
   * is. Null if that did not work. */
  make?: () => Promise<Found | null>;
}

export interface Added {
  address: string;
  /** What the picture shows, for people who cannot see it. */
  words: string;
}

export interface Hosts {
  /** Things to link to, best first. */
  find?: (query: string, want: 'anything' | 'people') => Promise<Found[]>;
  /** What a pasted address leads to, if it is one of this program. Null right away
   * for every other one. */
  ours?: (address: string) => Promise<Found | null> | null;
  /** Somebody followed a link. */
  open?: (to: { address: string } | { name: string }) => void;
  /** Where to load a picture from. Null shows its words instead. */
  picture?: (address: string) => string | null | Promise<string | null>;
  /** Keeps a pasted or dropped file and says where it is. */
  add?: (file: File) => Promise<Added>;
  /** Draws a node as a card. Returns what to do when it goes away. */
  card?: (node: { address: string; words: string }, dom: HTMLElement) => (() => void) | void;
  /** Takes pasted and dropped files instead of putting them into the text. */
  files?: (files: readonly File[]) => void;
  /** What to offer after a sign, in a small editor. */
  suggest?: Readonly<Record<string, (typed: string) => readonly Offered[]>>;
  languages: readonly string[];
}

/** One thing offered after a sign. */
export interface Offered {
  id: string;
  name: string;
  note?: string | undefined;
  /** What goes into the text. The name if left out. */
  text?: string | undefined;
  /** Makes it a link, such as "node:dana". */
  address?: string | undefined;
}

export const hosts = Facet.define<Hosts, Hosts>({ combine: (all) => all[0] ?? { languages: [] } });
