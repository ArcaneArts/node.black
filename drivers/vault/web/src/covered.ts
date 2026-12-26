// Nothing of a vault is on the screen while nobody looks, or while a phone shows its
// apps beside each other.

import { useUnseen } from '@node-black/ui';
import { useEffect, useState } from 'react';

export function useCovered(on: boolean): boolean {
  const [covered, setCovered] = useState(false);
  useUnseen(() => setCovered(true), on);
  useEffect(() => {
    if (!covered) return;
    const back = () => { if (document.visibilityState === 'visible') setCovered(false); };
    document.addEventListener('visibilitychange', back);
    addEventListener('focus', back);
    addEventListener('pageshow', back);
    return () => { document.removeEventListener('visibilitychange', back); removeEventListener('focus', back); removeEventListener('pageshow', back); };
  }, [covered]);
  return covered;
}
