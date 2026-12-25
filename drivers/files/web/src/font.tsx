import { Canvas, Loading } from '@node-black/ui';
import { type ReactNode, useEffect, useState } from 'react';
import { whyNot } from './reading.tsx';

const LETTERS = ['ABCDEFGHIJKLMNOPQRSTUVWXYZ', 'abcdefghijklmnopqrstuvwxyz', 'ÄÖÜ ÀÉÎÕ Åßçñø', '0123456789 €$£ % & @ # ! ? ( ) “ ” – ; :'];
const WORDS = 'The harbor is quiet before the first boats leave.';
const SIZES = [56, 36, 24, 18, 14];
let made = 0;

/** A font, as letters and as words in some sizes. The browser reads it. */
export function Font({ src, name, not }: { src: string; name: string; not: (why: string) => ReactNode }) {
  const [family, setFamily] = useState<string | null>(null);
  const [wrong, setWrong] = useState(false);
  useEffect(() => {
    // A name of its own, so it cannot stand in for a font of this computer.
    const own = `file-font-${(made += 1)}`;
    const face = new FontFace(own, `url(${JSON.stringify(src)})`);
    let here = true;
    face.load().then(() => { if (here) { document.fonts.add(face); setFamily(own); } }, () => { if (here) setWrong(true); });
    return () => {
      here = false;
      document.fonts.delete(face);
    };
  }, [src]);
  if (wrong) return not(whyNot({ message: 'not a font' }));
  if (!family) return <Loading />;
  return (
    <Canvas reason="A font can only be shown with itself" label={name}>
      <div style={{ fontFamily: family, overflowWrap: 'anywhere' }}>
        {LETTERS.map((line) => <p key={line} style={{ fontSize: 30, lineHeight: 1.5 }}>{line}</p>)}
        <div style={{ marginTop: 28 }}>
          {SIZES.map((size) => <p key={size} style={{ fontSize: size, lineHeight: 1.35, marginTop: 14 }}>{WORDS}</p>)}
        </div>
      </div>
    </Canvas>
  );
}
