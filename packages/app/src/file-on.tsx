// A file that is in something else and no node, such as one on a computer. It opens
// the way any file does.

import { Loading } from '@node-black/ui';
import { Suspense } from 'react';
import type { KindScreen } from './driver.ts';
import { load, useKinds } from './setup.tsx';

export function FileOn({ node, at }: KindScreen) {
  const screen = useKinds().web('file')?.screen;
  if (!screen) return null;
  const Screen = load(screen);
  return <Suspense fallback={<Loading as="page" />}><Screen node={node} at={at} /></Suspense>;
}
