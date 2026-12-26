// Parts of the app that come when somebody opens them. `lazy` of React does the same,
// but shows what stands in for one for at least 300 ms, also if it is there after 10.
//
// None of them is brought before somebody wants it. That was tried: while a style sheet
// is on its way, Safari shows nothing that is drawn meanwhile, on any page.

import { Loading } from '@node-black/ui';
import { type ComponentType, createContext, type ReactNode, useContext, useEffect, useState } from 'react';

const WAITS = <Loading />;
/** What stands in for a part of the app while it comes, if it is not `Loading`. */
export const Meanwhile = createContext<ReactNode>(WAITS);

/** A component that is brought once, however often it is shown. */
export function later<P extends object>(bring: () => Promise<{ default: ComponentType<P> }>): ComponentType<P> {
  let There: ComponentType<P> | undefined;
  let wrong: { why: unknown } | undefined;
  let coming: Promise<void> | undefined;
  return function Later(props: P) {
    const meanwhile = useContext(Meanwhile);
    const [, again] = useState(false);
    coming ??= bring().then((it) => { There = it.default; }, (why: unknown) => { wrong = { why }; });
    const waits = !There && !wrong;
    useEffect(() => {
      if (!waits) return;
      let on = true;
      void coming?.then(() => { if (on) again(true); });
      return () => { on = false; };
    }, [waits]);
    if (wrong) throw wrong.why;
    // What it brings in turn has nothing to do with this one.
    return There ? <Meanwhile value={WAITS}><There {...props} /></Meanwhile> : meanwhile;
  };
}
