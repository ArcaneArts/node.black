import { Canvas } from '@node-black/ui';

/** A video or a sound. The browser brings the controls. */
export function Player({ src, name, sound }: { src: string; name: string; sound: boolean }) {
  return (
    <Canvas reason="The browser plays these itself" label={name} tall={!sound}>
      {sound ? <audio src={src} controls style={{ width: '100%' }} /> : <video src={src} controls playsInline style={{ width: '100%', height: '100%', borderRadius: 14 }} />}
    </Canvas>
  );
}
