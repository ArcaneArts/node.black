// What the actions of the calendar driver answer with.

import type { Reply, Seen } from './events.ts';

export interface Guest {
  user?: string;
  email?: string;
  name?: string;
  answer?: Reply;
  note?: string;
  optional?: boolean;
}

/** What some of the words in a sentence were taken for. */
export interface Piece {
  what: 'day' | 'time' | 'repeats' | 'place' | 'people' | 'reminder' | 'link';
  text: string;
  from: number;
  to: number;
}

export interface AnswerTo {
  open: Seen & { notes?: string; rule?: string; rule_words?: string; guests?: Guest[]; organizer?: Guest; before?: number[]; touched?: number };
  understand: {
    title: string;
    start: number | string;
    end: number | string;
    place?: string;
    rule_words?: string;
    people: { text: string; user: string | null }[];
    guests: string[];
    parts: Piece[];
  };
  envelope: { to: string[]; subject: string; text: string; file: string };
  busy: { busy: [number, number][] };
  find_time: { times: { start: number; end: number; from: string; to: string; missing: string[] }[] };
}
