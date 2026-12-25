// What the app and the frame say to each other. The file comes from anybody, so
// it is only ever opened in the frame, which has no address, no cookies and no
// way out. This line is all that goes through.

export type Mark = 'bold' | 'italic' | 'underline' | 'strike';
export type ListKind = 'bullets' | 'numbers';

/** What a button can ask for. */
export type Command =
  | { do: 'mark'; mark: Mark }
  | { do: 'list'; kind: ListKind }
  | { do: 'style'; id: string }
  | { do: 'link'; href: string | null }
  | { do: 'picture'; bytes: ArrayBuffer; mime: 'image/png' | 'image/jpeg' | 'image/gif'; wide: number; high: number; name: string }
  | { do: 'table'; rows: number; columns: number }
  | { do: 'row' | 'column'; how: 'add' | 'remove' }
  | { do: 'undo' | 'redo' };

/** What is where the cursor is. */
export interface Now {
  marks: Mark[];
  list: ListKind | null;
  /** The style of the paragraph. */
  style: string | null;
  /** The cursor is in a link. */
  link: boolean;
  inTable: boolean;
  /** Something is chosen, so a link has words to stand on. */
  chosen: boolean;
  undo: boolean;
  redo: boolean;
  /** What cannot be done right here, by the name of the command. */
  cannot: string[];
}

export interface Style {
  id: string;
  name: string;
}

export type ToFrame =
  | { say: 'open'; bytes: ArrayBuffer; locked: boolean }
  | { say: 'lock'; locked: boolean }
  | { say: 'run'; command: Command }
  /** Answers without a file if there are no more changes than `had`. */
  | { say: 'save'; id: number; had: number }
  | { say: 'asset'; name: string; bytes: ArrayBuffer | null };

export type FromFrame =
  | { say: 'ready' }
  /** `tracks` is whether Word marks every change in it. */
  | { say: 'opened'; losses: string[]; tracks: boolean; styles: Style[] }
  | { say: 'refused'; why: Refused }
  | { say: 'now'; now: Now }
  /** Somebody changed something. `at` counts the changes. */
  | { say: 'changed'; at: number }
  | { say: 'saved'; id: number; at: number; bytes: ArrayBuffer | null }
  | { say: 'not-saved'; id: number; why: string }
  | { say: 'asset'; name: string }
  /** A key that belongs to the app. */
  | { say: 'key'; key: 'save' | 'find' };

export type Refused = 'password' | 'large' | 'old' | 'damaged';
