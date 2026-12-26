// The editor is large, and many people open the app to look at something else.
// So it comes with the first text that somebody opens.

import { later } from '../later.tsx';
import type { TextPartProps } from './part.tsx';
import type { TextPageProps } from './text-page.tsx';

/** The whole page of a node that is one text. */
export const TextPage = later<TextPageProps>(() => import('./text-page.tsx').then((all) => ({ default: all.TextPage })));
const Part = later<TextPartProps>(() => import('./part.tsx').then((all) => ({ default: all.TextPart })));

/** A text that is a part of something, such as what a row of a table says. */
export const TextPart = (props: TextPartProps) => <Part key={props.id} {...props} />;
