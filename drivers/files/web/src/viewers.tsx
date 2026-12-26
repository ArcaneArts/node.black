// What draws a file, by what it is. A line here and one in `what.ts` are all a new
// viewer needs. Pictures, films, web pages, PDFs and tables have more to do with
// the page around them, and are in `file.tsx`.

import { type FileVersion, later, type TextPageProps } from '@node-black/app';
import type { Entry } from '@node-black/client';
import type { ComponentType, ReactNode } from 'react';
import { EnvPage } from './env-page.tsx';
import { Inside } from './inside.tsx';
import { Mailbox } from './mailbox.tsx';
import { PeopleIn } from './people.tsx';
import type { Drawn, What } from './what.ts';

/** What every viewer gets. */
export interface Viewing {
  /** The file, which may be in an archive. Then it has no revision. */
  node: Entry;
  /** What is stored: the file itself, or the archive it is in. */
  holder: Entry;
  /** An earlier version somebody looks at. Only for a viewer that shows those. */
  past: FileVersion | undefined;
  /** What to show instead if it cannot be opened, with the reason for people. */
  not: (why: string) => ReactNode;
}

export interface Viewer {
  Show: ComponentType<Viewing>;
  /** It can show an earlier version. Others say that there is no preview. */
  past?: boolean;
  /** It fills the page and scrolls by itself. */
  full?: boolean;
}

export const VIEWERS: Readonly<Partial<Record<What, Viewer>>> = {
  log: { Show: later(() => import('./log/log-page.tsx')), past: true, full: true },
  env: { Show: EnvPage, past: true },
  archive: { Show: ({ node, holder, not }) => <Inside holder={holder} folder={`${node.ref}/inside`} not={not} /> },
  mailbox: { Show: Mailbox },
  people: { Show: PeopleIn },
};

/** The page of a text that is drawn as something else. */
export const TEXTS: Readonly<Record<Drawn, ComponentType<TextPageProps>>> = {
  settings: later(() => import('./settings/settings-page.tsx')),
};
