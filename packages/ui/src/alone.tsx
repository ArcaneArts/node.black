// An app that is about one thing. On a phone it has no tabs: its list is the app,
// and what every app needs stands at the top right of that list.

import { createContext, useContext } from 'react';
import { type Acts, under } from './acts.tsx';
import { useLink } from './host.tsx';
import { Count, LeadMark } from './marks.tsx';
import { openMenu } from './menu.tsx';
import type { Place } from './shell.tsx';
import { useWidth } from './width.ts';

/** What the window of an app for one job says about itself. */
export interface OneApp {
  /** Its first page. */
  home: { to: string; name: string };
  /** Whether what is open belongs to the app, and is not a page that every app
   * has, such as the trash. */
  own: boolean;
  /** Searching and the bell. */
  places: readonly Place[];
  /** Whoever is signed in, and what a press on their face offers. */
  person?: { lead: Place; acts: Acts } | undefined;
  /** Asks for everything on the screen again, for somebody who pulls the list. */
  again: () => Promise<unknown> | void;
}

export const Alone = createContext<OneApp | null>(null);

/** What a screen needs to know in an app for one job on a phone, and null
 * everywhere else. `first` is its first page, which has nothing to go back to. */
export function useAlone(back: boolean): (OneApp & { first: boolean }) | null {
  const one = useContext(Alone);
  const phone = useWidth() === 'phone';
  return one && phone ? { ...one, first: one.own && !back } : null;
}

/** The top right of the first page. */
export function Corner({ of: { places, person } }: { of: OneApp }) {
  const link = useLink();
  return (
    <nav className="nb-corner" aria-label="Places">
      {places.map((one) => (
        <a key={one.id} className="nb-act" data-kind="icon" {...link(one.to)} aria-label={one.count ? `${one.name}, ${one.count} new` : one.name}>
          <LeadMark lead={one} size={20} />
          {one.count !== undefined && <Count of={one.count} loud={one.loud ?? false} />}
        </a>
      ))}
      {person && (
        <button type="button" className="nb-act" data-kind="icon" aria-label={person.lead.name} aria-haspopup="menu" onClick={(e) => openMenu({ at: under(e.currentTarget), about: person.lead.name, acts: person.acts, on: undefined })}>
          <LeadMark lead={person.lead} size={26} />
        </button>
      )}
    </nav>
  );
}
