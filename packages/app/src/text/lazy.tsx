// The editor is large, and many people open the app to look at something else.
// So it comes with the first text that somebody opens.

import { Loading, QuickPage } from '@node-black/ui';
import { lazy, Suspense } from 'react';
import type { TextPartProps } from './part.tsx';
import type { TextPageProps } from './text-page.tsx';
import type { TextQuickProps } from './text-quick.tsx';

const Page = lazy(() => import('./text-page.tsx').then((all) => ({ default: all.TextPage })));
const Part = lazy(() => import('./part.tsx').then((all) => ({ default: all.TextPart })));

const Quick = lazy(() => import('./text-quick.tsx').then((all) => ({ default: all.TextQuick })));

/** A text in a quick look. It is the same editor as on its page. */
export const TextQuick = (props: TextQuickProps) => <Suspense fallback={<QuickPage room="reading"><Loading as="page" /></QuickPage>}><Quick key={props.node.ref} {...props} /></Suspense>;

/** The whole page of a node that is one text. */
export const TextPage = (props: TextPageProps) => <Suspense fallback={<Loading />}><Page {...props} /></Suspense>;

/** A text that is a part of something, such as what a row of a table says. */
export const TextPart = (props: TextPartProps) => <Suspense fallback={<Loading />}><Part key={props.id} {...props} /></Suspense>;
