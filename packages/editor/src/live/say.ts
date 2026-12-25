// What the editor and the server say to each other. The server's half is in
// crates/nbk-live/src/say.rs.

/** A change set in CodeMirror's JSON form. */
export type ChangeJson = (number | (number | string)[])[];
export type Place = [from: number, to: number];

export interface Update {
  /** The editor it came from. Empty for an AI or a program that saved the file. */
  client: string;
  by: string;
  change: ChangeJson;
}

export interface Guest {
  client: string;
  who: { id: string; name: string };
  ranges: Place[];
}

/** The first thing the editor says on every connection. */
export interface Join {
  client: string;
  session?: string;
  version: number;
}

export type Ask =
  | { type: 'push'; version: number; changes: ChangeJson[] }
  | { type: 'at'; version: number; ranges: Place[] };

export type Why = 'gone' | 'large' | 'stopped';

export type Tell =
  /** `client` is what the server calls this editor, in updates and among guests. */
  | { type: 'welcome'; client: string; session: string; version: number; revision: number; text: string | null; updates: Update[]; here: Guest[]; can_write: boolean; accepted: number }
  | { type: 'updates'; version: number; updates: Update[] }
  | { type: 'saved'; version: number; revision: number }
  | { type: 'here'; version: number; here: Guest[] }
  | { type: 'access'; can_write: boolean }
  | { type: 'trouble'; why: string }
  | { type: 'closed'; why: Why };
