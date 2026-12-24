// A file as bytes, and the same file as text. Whatever nobody touched has to
// come out exactly as it went in, so everything the text cannot hold is kept
// beside it: the encoding, the mark at the start, and how each line ends.

export type Encoding = 'utf-8' | 'utf-16le' | 'utf-16be' | 'windows-1252';
export type LineEnd = '\n' | '\r\n' | '\r';

export interface Opened {
  /** Lines end in "\n" here, whatever they end in on disk. */
  text: string;
  encoding: Encoding;
  /** Whether the file starts with a byte order mark. */
  marked: boolean;
  /** How most lines end, and how new ones will. */
  lineEnd: LineEnd;
  /** Lines that end some other way, by the place of their "\n" in the text. */
  odd: { at: number; end: LineEnd }[];
}

export type Kept = Omit<Opened, 'text'>;

export const PLAIN: Kept = { encoding: 'utf-8', marked: false, lineEnd: '\n', odd: [] };

export function open(bytes: Uint8Array): Opened {
  const { text, encoding, marked } = decode(bytes);
  return { ...splitEnds(text), encoding, marked };
}

/** The same for text that is already decoded. */
export function openText(text: string): Opened {
  const marked = text.startsWith('\uFEFF');
  return { ...splitEnds(marked ? text.slice(1) : text), encoding: 'utf-8', marked };
}

export function save(text: string, kept: Kept): Uint8Array {
  return encode(joinEnds(text, kept), kept);
}

function decode(bytes: Uint8Array): { text: string; encoding: Encoding; marked: boolean } {
  const [a, b, c] = bytes;
  if (a === 0xef && b === 0xbb && c === 0xbf) {
    const text = strict('utf-8', bytes.subarray(3));
    if (text !== null) return { text, encoding: 'utf-8', marked: true };
  }
  if (a === 0xff && b === 0xfe) {
    const text = strict('utf-16le', bytes.subarray(2));
    if (text !== null) return { text, encoding: 'utf-16le', marked: true };
  }
  if (a === 0xfe && b === 0xff) {
    const text = strict('utf-16be', bytes.subarray(2));
    if (text !== null) return { text, encoding: 'utf-16be', marked: true };
  }
  const text = strict('utf-8', bytes);
  if (text !== null) return { text, encoding: 'utf-8', marked: false };
  // Every byte means something here, so nothing can be lost.
  return { text: new TextDecoder('windows-1252').decode(bytes), encoding: 'windows-1252', marked: false };
}

function strict(encoding: 'utf-8' | 'utf-16le' | 'utf-16be', bytes: Uint8Array): string | null {
  try {
    return new TextDecoder(encoding, { fatal: true, ignoreBOM: true }).decode(bytes);
  } catch (e) {
    if (e instanceof TypeError) return null;
    throw e;
  }
}

function encode(text: string, { encoding, marked }: Kept): Uint8Array {
  if (encoding === 'windows-1252') {
    const bytes = westernBytes(text);
    // Something was typed that the old encoding has no byte for.
    return bytes ?? new TextEncoder().encode(text);
  }
  const whole = marked ? `\uFEFF${text}` : text;
  if (encoding === 'utf-8') return new TextEncoder().encode(whole);
  const bytes = new Uint8Array(whole.length * 2);
  const view = new DataView(bytes.buffer);
  for (let i = 0; i < whole.length; i++) view.setUint16(i * 2, whole.charCodeAt(i), encoding === 'utf-16le');
  return bytes;
}

let western: Map<string, number> | null = null;

function westernBytes(text: string): Uint8Array | null {
  western ??= new Map([...new TextDecoder('windows-1252').decode(Uint8Array.from({ length: 256 }, (_, i) => i))].map((char, i) => [char, i]));
  const bytes = new Uint8Array(text.length);
  for (let i = 0; i < text.length; i++) {
    const byte = western.get(text.charAt(i));
    if (byte === undefined) return null;
    bytes[i] = byte;
  }
  return bytes;
}

function splitEnds(source: string): Pick<Opened, 'text' | 'lineEnd' | 'odd'> {
  if (!source.includes('\r')) return { text: source, lineEnd: '\n', odd: [] };
  const all: { at: number; end: LineEnd }[] = [];
  const many = { '\n': 0, '\r\n': 0, '\r': 0 };
  let taken = 0;
  const text = source.replace(/\r\n?|\n/g, (found, at: number) => {
    const end = found === '\r\n' ? '\r\n' : found === '\r' ? '\r' : '\n';
    many[end] += 1;
    all.push({ at: at - taken, end });
    taken += found.length - 1;
    return '\n';
  });
  const lineEnd: LineEnd = many['\r\n'] >= many['\n'] && many['\r\n'] >= many['\r'] ? '\r\n' : many['\n'] >= many['\r'] ? '\n' : '\r';
  return { text, lineEnd, odd: all.filter(({ end }) => end !== lineEnd) };
}

function joinEnds(text: string, { lineEnd, odd }: Kept): string {
  if (odd.length === 0) return lineEnd === '\n' ? text : text.replaceAll('\n', lineEnd);
  const ends = new Map(odd.map(({ at, end }) => [at, end]));
  return text.replace(/\n/g, (_, at: number) => ends.get(at) ?? lineEnd);
}
