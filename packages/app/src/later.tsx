// Parts of the app that come when somebody opens them. `lazy` of React does the same,
// but shows what stands in for one for at least 300 ms, also if it is there after 10.

import { Loading } from '@node-black/ui';
import { type ComponentType, createContext, type ReactNode, useContext, useEffect, useReducer } from 'react';

const WAITS = <Loading />;
/** What stands in for a part of the app while it comes, if it is not `Loading`. */
export const Meanwhile = createContext<ReactNode>(WAITS);

/** A part that comes later, and can be asked to come before somebody opens it. */
export type Later<P> = ComponentType<P> & { ahead: () => Promise<void> };

/** What is brought ahead of time right now, and what somebody waits for. Never both at
 * once: Safari puts no style sheet to use while another one is on its way, and a page
 * without its styles measures itself wrongly. */
let bringing: Promise<void> | undefined;
const wanted = new Set<Promise<void>>();

/** A component that is brought once, however often it is shown. */
export function later<P extends object>(bring: () => Promise<{ default: ComponentType<P> }>): Later<P> {
  let There: ComponentType<P> | undefined;
  let wrong: { why: unknown } | undefined;
  let coming: Promise<void> | undefined;
  const come = async (early: boolean) => {
    try {
      const it = await bring();
      if (!early) await bringing;
      There = it.default;
    } catch (why) {
      wrong = { why };
    }
  };
  const open = () => {
    const its = come(false);
    wanted.add(its);
    void its.then(() => wanted.delete(its));
    return its;
  };
  function Later(props: P) {
    const meanwhile = useContext(Meanwhile);
    const [, again] = useReducer((many: number) => many + 1, 0);
    const waits = There || wrong ? undefined : (coming ??= open());
    useEffect(() => {
      if (!waits) return;
      let on = true;
      void waits.then(() => { if (on) again(); });
      return () => { on = false; };
    }, [waits]);
    if (wrong) throw wrong.why;
    // What it brings in turn has nothing to do with this one.
    return There ? <Meanwhile value={WAITS}><There {...props} /></Meanwhile> : meanwhile;
  }
  const ahead = async () => {
    while (wanted.size > 0) await Promise.all(wanted);
    if (There || coming) return coming;
    coming = come(true).then(() => {
      if (There) return;
      // It did not come. Whoever opens it asks again, and hears why.
      wrong = undefined;
      coming = undefined;
    });
    bringing = coming;
    return coming;
  };
  return Object.assign(Later, { ahead });
}
