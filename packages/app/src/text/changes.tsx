import { Compare } from '@node-black/editor';
import { Canvas } from '@node-black/ui';
import { useEffect, useRef } from 'react';

/** What one version of a text changed, line by line. */
export function Changes({ name, before, after }: { name: string; before: string; after: string }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!box.current) return;
    const made = new Compare({ parent: box.current, name, before, after, columns: 1, brief: false });
    return () => made.destroy();
  }, [name, before, after]);
  return <Canvas reason="A comparison of two texts" label={`What changed in ${name}`} tall><div ref={box} style={{ height: '100%' }} /></Canvas>;
}
