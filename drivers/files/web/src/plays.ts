// Which films and sounds play where, in words. Browsers only say yes or no, and
// people want to know what would help.

/** What the server says about a film or a song. */
export interface About {
  picture?: string | null;
  sound?: string | null;
  /** It can make a copy that plays everywhere. */
  copies: boolean;
}

export function aboutOf(text: string | null | undefined): About | undefined {
  try {
    const it = JSON.parse(text ?? '') as { media?: { picture?: string | null; sound?: string | null }; copies?: boolean };
    return { picture: it.media?.picture ?? null, sound: it.media?.sound ?? null, copies: it.copies === true };
  } catch {
    return undefined;
  }
}

interface Codec {
  /** What people call it. */
  name: string;
  where: string;
}
const NOWHERE = 'No browser does.';
const SAFARI = 'Safari does, and so do Chrome and Edge on most Macs and Windows computers.';
/** By how it is written in the file, the longest first. */
const PICTURES: readonly [starts: string, codec: Codec][] = [
  ['hvc1', { name: 'HEVC', where: SAFARI }], ['hev1', { name: 'HEVC', where: SAFARI }], ['dvh', { name: 'Dolby Vision', where: 'Safari does.' }], ['mpegh', { name: 'HEVC', where: SAFARI }],
  ['av01', { name: 'AV1', where: 'Chrome, Edge and Firefox do, and Safari on newer devices.' }], ['av1', { name: 'AV1', where: 'Chrome, Edge and Firefox do, and Safari on newer devices.' }],
  ['ap', { name: 'ProRes', where: 'Safari on a Mac does.' }], ['mp4v', { name: 'MPEG-4 from before 2005', where: 'Safari does, sometimes.' }],
  ['mpeg4/iso/asp', { name: 'DivX or Xvid', where: NOWHERE }], ['xvid', { name: 'Xvid', where: NOWHERE }], ['divx', { name: 'DivX', where: NOWHERE }], ['dx50', { name: 'DivX', where: NOWHERE }],
  ['mjpg', { name: 'Motion JPEG', where: NOWHERE }], ['jpeg', { name: 'Motion JPEG', where: 'Safari does, sometimes.' }], ['s263', { name: 'H.263, as old phones wrote it', where: 'Safari does.' }],
  ['mpeg2', { name: 'MPEG-2', where: NOWHERE }], ['mpeg1', { name: 'MPEG-1', where: NOWHERE }],
];
const ENDINGS: Readonly<Record<string, Codec>> = {
  mkv: { name: 'this Matroska film', where: 'Chrome and Edge do, if they know what is in it.' }, avi: { name: 'AVI', where: NOWHERE }, wmv: { name: 'Windows Media', where: NOWHERE }, asf: { name: 'Windows Media', where: NOWHERE }, wma: { name: 'Windows Media', where: NOWHERE },
  flv: { name: 'Flash Video', where: NOWHERE }, mpg: { name: 'MPEG', where: NOWHERE }, mpeg: { name: 'MPEG', where: NOWHERE }, vob: { name: 'a film from a DVD', where: NOWHERE }, mts: { name: 'AVCHD', where: NOWHERE }, m2ts: { name: 'AVCHD', where: NOWHERE }, mxf: { name: 'MXF', where: NOWHERE },
  '3gp': { name: '3GP', where: 'Safari does.' }, ogv: { name: 'Ogg Theora', where: 'Firefox does.' }, webm: { name: 'this WebM film', where: 'Chrome, Edge and Firefox do.' },
  aif: { name: 'AIFF', where: 'Safari does.' }, aiff: { name: 'AIFF', where: 'Safari does.' }, caf: { name: 'CAF', where: 'Safari does.' }, amr: { name: 'AMR', where: NOWHERE }, ac3: { name: 'Dolby Digital', where: 'Safari does.' }, ape: { name: "Monkey's Audio", where: NOWHERE }, wv: { name: 'WavPack', where: NOWHERE }, mka: { name: 'Matroska', where: 'Chrome and Edge do, if they know what is in it.' },
};

/** What a file is that did not play. */
export function codecOf(name: string, sound: boolean, about: About | undefined): Codec {
  const picture = sound ? '' : (about?.picture ?? '').toLowerCase();
  const found = picture && PICTURES.find(([starts]) => picture.startsWith(starts))?.[1];
  if (found) return found;
  if ((about?.sound ?? '').toLowerCase().startsWith('alac')) return { name: 'Apple Lossless', where: 'Safari does.' };
  return ENDINGS[name.slice(name.lastIndexOf('.') + 1).toLowerCase()] ?? { name: sound ? 'this sound' : 'this film', where: 'It may be damaged, or be packed in a way this browser does not know.' };
}
