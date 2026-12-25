/// <reference path="./reconciler.d.ts" />
// React for a place without a page. What an app draws becomes a tree of plain
// data, which is all that ever leaves it. Its functions stay here and go out as
// a name to call them by.

import { type ComponentType, createContext, createElement, type ReactNode } from 'react';
import Reconciler from 'react-reconciler';
import { ConcurrentRoot, DefaultEventPriority } from 'react-reconciler/constants.js';
import { type Fn, PARTS, wrongProps } from './parts.ts';

/** One thing on the page. A text is a text. */
export type Drawn = string | { id: number; part: string; props: Record<string, unknown>; inside: Drawn[] };

interface Item {
  id: number;
  part: string;
  props: Record<string, unknown>;
  inside: (Item | Word)[];
  hidden: boolean;
}
interface Word {
  text: string;
  hidden: boolean;
}
interface Root {
  inside: (Item | Word)[];
  changed: () => void;
}

/** More than this is no page. It ends an app that never stops drawing. */
const MOST = 20_000;

const put = (all: (Item | Word)[], one: Item | Word, before?: Item | Word): void => {
  const at = all.indexOf(one);
  if (at >= 0) all.splice(at, 1);
  const to = before ? all.indexOf(before) : -1;
  if (to < 0) all.push(one);
  else all.splice(to, 0, one);
};
const take = (all: (Item | Word)[], one: Item | Word): void => {
  const at = all.indexOf(one);
  if (at >= 0) all.splice(at, 1);
};

let next = 0;
let priority = 0;
const NOTHING = {};
const no = (): null => null;
const never = (): boolean => false;
const nothing = (): void => {};

const reconciler = Reconciler({
  rendererPackageName: 'node-black-app', rendererVersion: '1', extraDevToolsConfig: null,
  isPrimaryRenderer: true, warnsIfNotActing: false, supportsMutation: true, supportsPersistence: false, supportsHydration: false, supportsMicrotasks: true,
  noTimeout: -1,
  scheduleTimeout: (does: () => void, ms: number) => setTimeout(does, ms), cancelTimeout: (id: number) => clearTimeout(id),
  scheduleMicrotask: (does: () => void) => { void Promise.resolve().then(does); },
  createInstance: (part: string, props: Record<string, unknown>): Item => ({ id: next++, part, props, inside: [], hidden: false }),
  createTextInstance: (text: string): Word => ({ text, hidden: false }),
  appendInitialChild: (to: Item, one: Item | Word) => put(to.inside, one),
  appendChild: (to: Item, one: Item | Word) => put(to.inside, one),
  appendChildToContainer: (to: Root, one: Item | Word) => put(to.inside, one),
  insertBefore: (to: Item, one: Item | Word, before: Item | Word) => put(to.inside, one, before),
  insertInContainerBefore: (to: Root, one: Item | Word, before: Item | Word) => put(to.inside, one, before),
  removeChild: (from: Item, one: Item | Word) => take(from.inside, one),
  removeChildFromContainer: (from: Root, one: Item | Word) => take(from.inside, one),
  clearContainer: (root: Root) => { root.inside = []; },
  commitUpdate: (item: Item, _part: string, _before: unknown, props: Record<string, unknown>) => { item.props = props; },
  commitTextUpdate: (word: Word, _before: string, text: string) => { word.text = text; },
  hideInstance: (item: Item) => { item.hidden = true; }, unhideInstance: (item: Item) => { item.hidden = false; },
  hideTextInstance: (word: Word) => { word.hidden = true; }, unhideTextInstance: (word: Word) => { word.hidden = false; },
  prepareForCommit: no, resetAfterCommit: (root: Root) => root.changed(),
  finalizeInitialChildren: never, shouldSetTextContent: never, resetTextContent: nothing, commitMount: nothing,
  getRootHostContext: () => NOTHING, getChildHostContext: () => NOTHING, getPublicInstance: no,
  getInstanceFromNode: no, beforeActiveInstanceBlur: nothing, afterActiveInstanceBlur: nothing, preparePortalMount: nothing, prepareScopeUpdate: nothing, getInstanceFromScope: no, detachDeletedInstance: nothing,
  setCurrentUpdatePriority: (to: number) => { priority = to; }, getCurrentUpdatePriority: () => priority, resolveUpdatePriority: () => priority || DefaultEventPriority,
  trackSchedulerEvent: nothing, resolveEventType: no, resolveEventTimeStamp: () => -1.1, shouldAttemptEagerTransition: never, requestPostPaintCallback: nothing,
  maySuspendCommit: never, maySuspendCommitOnUpdate: never, maySuspendCommitInSyncRender: never, preloadInstance: () => true, startSuspendingCommit: no, suspendInstance: nothing, suspendOnActiveViewTransition: nothing, waitForCommitToBeReady: no, getSuspendedCommitReason: no,
  NotPendingTransition: null, HostTransitionContext: createContext(null), resetFormInstance: nothing, bindToConsole: () => nothing,
} as never) as { createContainer: (...all: unknown[]) => unknown; updateContainer: (what: ReactNode, root: unknown, above: null, done: null) => void };

/** The components, as an app gets them. Each says at once what is wrong with its
 * props, in the words of the guide. */
export const COMPONENTS: Readonly<Record<string, ComponentType<Record<string, unknown>>>> = Object.fromEntries(Object.entries(PARTS).map(([name, part]) => {
  const It = (props: Record<string, unknown>) => {
    const wrong = wrongProps(part.props, props);
    if (wrong) throw new Error(`<${name}>: ${wrong}.`);
    const { children, ...rest } = props;
    if (children !== undefined && children !== null && !part.holds && !part.words) throw new Error(`<${name}> takes nothing between its tags.`);
    return createElement(name, rest, children as ReactNode);
  };
  return [name, Object.defineProperty(It, 'name', { value: name })];
}));

export interface Page {
  /** Calls a function of the app by the name it went out with. */
  call: (fn: string, given: readonly unknown[]) => unknown;
}

/** Draws an app, and again whenever something in it changes. */
export function draw(App: ComponentType, shows: (tree: Drawn[]) => void, broke: (error: Error) => void): Page {
  let functions = new Map<string, (...given: unknown[]) => unknown>();
  let waiting = false;
  const root: Root = {
    inside: [],
    changed: () => {
      if (waiting) return;
      waiting = true;
      void Promise.resolve().then(() => {
        waiting = false;
        const now = new Map<string, (...given: unknown[]) => unknown>();
        let count = 0;
        const plain = (value: unknown, at: string): unknown => {
          if (typeof value === 'function') {
            now.set(at, value as (...given: unknown[]) => unknown);
            return { fn: at } satisfies Fn;
          }
          if (Array.isArray(value)) return value.map((one, i) => plain(one, `${at}.${i}`));
          if (typeof value === 'object' && value !== null) return Object.fromEntries(Object.entries(value).map(([name, one]) => [name, plain(one, `${at}.${name}`)]));
          return value;
        };
        const out = (one: Item | Word): Drawn[] => {
          if (one.hidden) return [];
          if ((count += 1) > MOST) throw new Error(`An app can show ${MOST.toLocaleString('en')} things at most.`);
          if ('text' in one) return [one.text];
          // What is between its tags is in `inside`, already drawn.
          const { children: _, ...props } = one.props;
          return [{ id: one.id, part: one.part, props: plain(props, String(one.id)) as Record<string, unknown>, inside: one.inside.flatMap(out) }];
        };
        try {
          const tree = root.inside.flatMap(out);
          // What was on the page a moment ago may be pressed on its way here.
          functions = new Map([...[...functions].filter(([name]) => !now.has(name)).slice(-MOST), ...now]);
          shows(tree);
        } catch (e) {
          broke(e as Error);
        }
      });
    },
  };
  const failed = (e: unknown) => broke(e instanceof Error ? e : new Error(String(e)));
  const container = reconciler.createContainer(root, ConcurrentRoot, null, false, null, '', failed, nothing, nothing, nothing, null);
  reconciler.updateContainer(createElement(App), container, null, null);
  return { call: (fn, given) => functions.get(fn)?.(...given) };
}
