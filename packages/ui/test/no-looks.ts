// Fails to compile if a component takes a class name or a style. Nothing runs
// this file: `pnpm types` reads it.

import type { ReactNode } from 'react';
import type * as ui from '../src/index.ts';

type Props<C> = C extends (props: infer P, ...rest: never[]) => ReactNode ? P : never;
type Has<P, K extends string> = P extends unknown ? (K extends keyof P ? true : never) : never;
/** The names of all components that let a screen change how they look. */
type Open = { [K in keyof typeof ui]: K extends Capitalize<string & K> ? ([Has<Props<(typeof ui)[K]>, 'className' | 'style' | 'color' | 'css'>] extends [never] ? never : K) : never }[keyof typeof ui];

/** If this line has an error, it names the component that has to change. */
export const none: [Open] extends [never] ? 'no component can be restyled' : Open = 'no component can be restyled';
