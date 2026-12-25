// The editor is large, and many people open the app to look at something else.
// So it comes with the first text that somebody opens.

import { Loading } from '@node-black/ui';
import { lazy, Suspense } from 'react';
import type { TextPageProps } from './text-page.tsx';

const Page = lazy(() => import('./text-page.tsx').then((all) => ({ default: all.TextPage })));

/** The whole page of a node that is one text. */
export const TextPage = (props: TextPageProps) => <Suspense fallback={<Loading />}><Page {...props} /></Suspense>;
