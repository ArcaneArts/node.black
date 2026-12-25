// The line between this package and the server. `http.ts` is the real thing
// behind it, and `stand-in/` plays the server in memory.

import type { Answer, Event, Input, OpId, Wrong } from './generated.ts';

export interface RunOptions {
  /** If a request with the same ID was done before, nothing is done and the
   * first answer comes again. */
  request?: string | undefined;
  /** Contents to go along, for an operation that takes them. */
  bytes?: Blob | undefined;
  signal?: AbortSignal | undefined;
  onProgress?: ((sent: number, all: number) => void) | undefined;
}

/** A connection for one text that several people have open. What is said on it
 * is up to the editor, and so is trying again. */
export interface TextLine {
  send(text: string): void;
  close(): void;
}

export interface Wire {
  /** Does one operation. Fails with a `Problem` if the server said no, and with
   * `Unreachable` if it said nothing. */
  run<O extends OpId>(op: O, input: Input<O>, options?: RunOptions): Promise<Answer<O>>;
  /** Where a browser can load contents from, for a picture or a download. */
  address(input: Input<'read'>, options?: { download?: boolean }): string;
  /** Hears what changes. Connects again by itself, and gives a `behind` event
   * if something may have been missed. Returns what stops it. */
  watch(input: Input<'watch'>, hear: (event: Event) => void): () => void;
  /** Opens a text to type in it together with others. This is what the editor
   * asks for as `connect`. Nothing where there can be no lasting connection, and
   * then the text has to be saved with `write`. */
  text?(input: Input<'get'>, hears: { open: () => void; message: (text: string) => void; close: () => void }): TextLine | undefined;
  /** Whether the server can be reached right now. */
  online: { get(): boolean; subscribe(tell: () => void): () => void };
}

/** The server said no. */
export class Problem extends Error {
  readonly wrong: Wrong;
  /** They have to show once more that it is them. */
  readonly prove: boolean;
  constructor(wrong: Wrong, message: string = inWords(wrong), prove = false) {
    super(message);
    this.name = 'Problem';
    this.wrong = wrong;
    this.prove = prove;
  }
}

/** Whether their sign-in does not work any more, for whatever reason: it ended,
 * or somebody cut it off. */
export const isOut = (e: unknown): boolean => e instanceof Problem && (e.wrong.error === 'signed_out' || e.wrong.error === 'cut_off');

/** Nobody answered. The change may or may not have been made, so send it again
 * with the same request ID. */
export class Unreachable extends Error {
  constructor(message = 'The server cannot be reached') {
    super(message);
    this.name = 'Unreachable';
  }
}

const LEVEL = { read: 'Read', write: 'Write', admin: 'Admin' } as const;

/** What went wrong, for the person who tried. */
export function inWords(wrong: Wrong): string {
  switch (wrong.error) {
    case 'signed_out':
      return 'You are signed out';
    case 'cut_off':
      return 'This was cut off from your account';
    case 'prove':
      return 'Show that it is you first';
    case 'not_found':
      return `${capital(wrong.what)} is not there any more`;
    case 'no_access':
      return `This needs ${LEVEL[wrong.needs]}`;
    case 'bad_input':
      return `${capital(wrong.field)} ${wrong.why}`;
    case 'refused':
      return capital(wrong.why);
    case 'taken':
      return `There is something called ${wrong.name} here already`;
    case 'conflict':
      return `${capital(wrong.what)} was changed in the meantime`;
    case 'full':
      return `There is no room left in ${wrong.what}`;
    case 'unsupported':
      return `This cannot do that: ${wrong.what}`;
    case 'unavailable':
      return `${capital(wrong.what)} is not answering. Try again later.`;
    case 'broken':
      return `Something is broken: ${wrong.why}`;
    default: {
      const never: never = wrong;
      return never;
    }
  }
}
const capital = (text: string) => text.slice(0, 1).toUpperCase() + text.slice(1);
