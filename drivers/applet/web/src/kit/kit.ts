// What an app is made with, apart from its components: looking at the places it
// was given, changing them, and time. It knows one way out, `Outside`, which is a
// message to whoever runs the app.

import * as React from 'react';
import { COMPONENTS, draw, type Drawn, type Page } from './draw.ts';
import { NAMES } from './parts.ts';
import { clock, day, today } from './times.ts';

export interface Person {
  id: string;
  name: string;
}
export interface Answer {
  ok?: unknown;
  error?: string;
}
/** A change that was refused, which is no mistake of the app. */
export class Refused extends Error {}

export interface Outside {
  /** Asks about a place, and goes on hearing about it. Returns what ends it. */
  look: (place: string, what: string, input: unknown, tell: (answer: Answer) => void) => () => void;
  act: (place: string, action: string, input: unknown, on: unknown) => Promise<unknown>;
  say: (text: string) => void;
  /** Everybody here, and who is looking. */
  people: readonly Person[];
  me: string;
}

interface Field {
  id: string;
  name: string;
  type: string;
  options?: readonly { id: string; name: string }[];
}
type Values = Record<string, unknown>;
interface Looked<T> {
  data: T | undefined;
  loading: boolean;
  error: string | undefined;
}

const NONE: readonly never[] = [];

function hooks(outside: Outside) {
  /** One question that several components may ask. */
  const asked = new Map<string, { now: Looked<unknown>; tell: Set<() => void>; stop: () => void }>();
  const useLook = <T,>(place: string, what: string, input: Values): Looked<T> => {
    if (typeof place !== 'string') throw new Error('Say which place, by its name in `uses`.');
    const key = JSON.stringify([place, what, input]);
    const hold = () => {
      let it = asked.get(key);
      if (!it) {
        const made = { now: { data: undefined, loading: true, error: undefined } as Looked<unknown>, tell: new Set<() => void>(), stop: () => {} };
        asked.set(key, made);
        made.stop = outside.look(place, what, input, (answer) => {
          made.now = answer.error === undefined ? { data: answer.ok, loading: false, error: undefined } : { data: made.now.data, loading: false, error: answer.error };
          made.tell.forEach((tell) => tell());
        });
        it = made;
      }
      return it;
    };
    return React.useSyncExternalStore((tell) => {
      const it = hold();
      it.tell.add(tell);
      return () => {
        it.tell.delete(tell);
        // Somebody else may ask the same in a moment.
        setTimeout(() => {
          if (it.tell.size > 0 || asked.get(key) !== it) return;
          asked.delete(key);
          it.stop();
        }, 1000);
      };
    }, () => hold().now) as Looked<T>;
  };

  const useRows = (place: string, input: Values = {}) => {
    const { data, loading, error } = useLook<{ rows: { id: string; values: Values; done?: boolean; archived?: boolean; parent?: string }[]; fields: Field[]; count: number }>(place, 'rows', input);
    return React.useMemo(() => {
      const fields = data?.fields ?? NONE;
      // People see names of choices, so an app does too, and sends them back.
      const choices = new Map(fields.filter((one) => one.options).map((one) => [one.id, new Map(one.options?.map((each) => [each.id, each.name]))]));
      const named = (id: string, value: unknown): unknown => {
        const names = choices.get(id);
        if (!names) return value;
        return Array.isArray(value) ? value.map((one) => names.get(one as string) ?? one) : (names.get(value as string) ?? value);
      };
      const rows = (data?.rows ?? NONE).map((row) => ({ ...Object.fromEntries(Object.entries(row.values).map(([id, value]) => [id, named(id, value)])), id: row.id, ...(row.done !== undefined && { done: row.done }), ...(row.archived && { archived: true }), ...(row.parent !== undefined && { parent: row.parent }) }));
      return { rows, fields: fields.map(({ id, name, type, options }) => ({ id, name, type, ...(options && { options: options.map((one) => one.name) }) })), count: data?.count ?? 0, loading, error };
    }, [data, loading, error]);
  };
  const useEvents = (place: string, input: Values) => {
    const { data, loading, error } = useLook<{ events: Values[] }>(place, 'events', input);
    // Only one that repeats has a key.
    const events = React.useMemo(() => (data?.events ?? NONE).map((one) => ({ ...one, key: one['key'] ?? '' })), [data]);
    return { events, loading, error };
  };
  const useRecords = (place: string, type: string, input: Values = {}) => {
    const { data, loading, error } = useLook<{ records: Values[] }>(place, 'records', { ...input, type });
    return { records: data?.records ?? NONE, loading, error };
  };
  const useText = (place: string) => {
    const { data, loading, error } = useLook<{ text: string }>(place, 'text', {});
    return { text: data?.text ?? '', loading, error };
  };
  const useInside = (place: string) => {
    const { data, loading, error } = useLook<{ files: Values[] }>(place, 'inside', {});
    return { files: data?.files ?? NONE, loading, error };
  };
  return {
    useRows, useEvents, useRecords, useText, useInside,
    usePeople: () => outside.people,
    useMe: () => outside.people.find((one) => one.id === outside.me) ?? { id: outside.me, name: 'You' },
    act: (place: string, action: string, input: unknown = {}, on?: unknown) => outside.act(place, action, input, on),
    say: (text: unknown) => outside.say(String(text)),
    today, day, clock,
  };
}

/** Everything in `NAMES`, in that order, for the function that `readApp` made. */
function everything(outside: Outside): unknown[] {
  const { useState, useEffect, useMemo, useCallback, useRef, useReducer, Fragment } = React;
  const all: Record<string, unknown> = { ...COMPONENTS, useState, useEffect, useMemo, useCallback, useRef, useReducer, Fragment, ...hooks(outside) };
  return NAMES.map((name) => all[name]);
}

/** The function around the code of an app. */
export type Made = (h: typeof React.createElement, ...all: unknown[]) => React.ComponentType;

export function start(made: Made, outside: Outside, shows: (tree: Drawn[]) => void, broke: (error: Error) => void): Page | null {
  try {
    const App = made(React.createElement, ...everything(outside));
    if (typeof App !== 'function') throw new Error('What is exported has to be a component: export default function App() { … }');
    return draw(App, shows, broke);
  } catch (e) {
    broke(e instanceof Error ? e : new Error(String(e)));
    return null;
  }
}
