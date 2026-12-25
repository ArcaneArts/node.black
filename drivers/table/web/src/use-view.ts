// Changing a view. One that everybody uses changes for everybody, so the page
// says so, and offers to keep it to oneself. Whoever can only read gets a view
// of their own right away.

import { replace, useRoute, withQuery } from '@node-black/app';
import { type Client, nodeOf, refOf } from '@node-black/client';
import { say } from '@node-black/ui';
import { useEffect, useMemo, useState } from 'react';
import type { View, ViewType } from './model.ts';
import type { ViewDoes } from './view-bar.tsx';

/** What was just changed for everybody. */
export interface ForAll { view: string; said: string; onlyMe: () => void }

/** What a copy takes along: everything but its name and its place. */
function settingsOf(view: View): Record<string, unknown> {
  const { name: _, pos: __, type: ___, ...rest } = view.fields as Record<string, unknown>;
  return rest;
}

export function useView(client: Client, ref: string, view: View | undefined, may: boolean): { does: ViewDoes; forAll: ForAll | null; quietly: (settings: Record<string, unknown>) => void } {
  const { query } = useRoute();
  const [forAll, setForAll] = useState<ForAll | null>(null);
  useEffect(() => { setForAll((was) => (was?.view === view?.id ? was : null)); }, [view?.id]);
  return useMemo(() => {
    const node = refOf(nodeOf(ref));
    const run = (action: string, input: Record<string, unknown>, on?: string) => client.do('call', { ref: node, action, ...(on !== undefined && { on }), input });
    const kind = view?.mine ? 'my_view' : 'view';
    // Like the tabs, and not like a page: going to one is an animation, and
    // nothing can be pressed while that runs.
    const goTo = (id: string) => replace(withQuery(query, { view: id }));
    const make = (name: string, type: ViewType, mine: boolean, settings: Record<string, unknown>, said: string) => {
      const it = run(mine ? 'add_my_view' : 'add_view', { name, type, ...settings });
      const made = it.done;
      void it.done.then((answer) => {
        const id = (answer as { reply?: { id?: string } }).reply?.id;
        if (id) goTo(id);
        say(said, () => { it.undo(); replace(withQuery(query, { view: view?.id ?? null })); });
      }, () => {});
      return made;
    };
    const own = (change: Readonly<Record<string, unknown>> = {}) => {
      if (!view) return Promise.resolve();
      const settings = Object.fromEntries(Object.entries({ ...settingsOf(view), ...change }).filter(([, one]) => one !== null));
      return make(`${view.name}, mine`, view.type, true, settings, 'This view is only yours');
    };
    const does: ViewDoes = {
      change: (settings, said) => {
        if (!view) return;
        if (!may && !view.mine) return void own(settings);
        const it = run(`change_${kind}`, settings, view.id);
        if (!view.mine && said) setForAll({ view: view.id, said, onlyMe: () => {
          setForAll(null);
          // One after the other: an undo gives up when something else in the
          // table changes at the same moment.
          own(settings).then(() => it.undo(), () => {});
        } });
      },
      add: (name, type, mine) => void make(name, type, mine, {}, `${name} is a view now`),
      own: () => void own(),
      rename: (name) => { if (view) run(`change_${kind}`, { name }, view.id); },
      remove: () => {
        if (!view) return;
        const it = run(`remove_${kind}`, {}, view.id);
        replace(withQuery(query, { view: null }));
        say(`${view.name} is removed. Its rows are still here`, () => { it.undo(); goTo(view.id); });
      },
    };
    // Widths and the order of columns are changed all the time, so nothing is
    // said about them.
    return { does, forAll, quietly: (settings) => { if (view && (may || view.mine)) run(`change_${kind}`, settings, view.id); } };
  }, [client, ref, view, may, query, forAll]);
}
