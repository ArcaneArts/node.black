// A file that is in something else and no node, such as one on a computer. It opens
// the way any file does.

import type { KindScreen } from './driver.ts';
import { load, useKinds } from './setup.tsx';

export function FileOn({ node, at }: KindScreen) {
  const screen = useKinds().web('file')?.screen;
  if (!screen) return null;
  const Screen = load(screen);
  return <Screen node={node} at={at} />;
}
