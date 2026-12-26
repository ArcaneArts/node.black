// The editor is large, and many people open the app to look at something else.
// So it comes with the first text that somebody opens.

import { Loading, QuickPage } from '@node-black/ui';
import { later, Meanwhile } from '../later.tsx';
import type { TextPartProps } from './part.tsx';
import type { TextPageProps } from './text-page.tsx';
import type { TextQuickProps } from './text-quick.tsx';

/** The whole page of a node that is one text. */
export const TextPage = later<TextPageProps>(() => import('./text-page.tsx').then((all) => ({ default: all.TextPage })));
const Part = later<TextPartProps>(() => import('./part.tsx').then((all) => ({ default: all.TextPart })));
const Quick = later<TextQuickProps>(() => import('./text-quick.tsx').then((all) => ({ default: all.TextQuick })));

/** A text that is a part of something, such as what a row of a table says. */
export const TextPart = (props: TextPartProps) => <Part key={props.id} {...props} />;

const COMING = <QuickPage room="reading"><Loading as="page" /></QuickPage>;
/** A text in a quick look. It is the same editor as on its page. */
export const TextQuick = (props: TextQuickProps) => <Meanwhile value={COMING}><Quick key={props.node.ref} {...props} /></Meanwhile>;
