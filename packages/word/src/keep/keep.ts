// The editor writes every part of a file anew. This puts back, byte for byte,
// each part that still means what it did, and finds out what would get lost.

import { mendXml } from './mend.ts';
import { same, sameList, textOf } from './xml.ts';
import { pack, type Parts, unpack } from './zip.ts';

const isXml = (name: string) => /\.(?:xml|rels)$/i.test(name);
const isList = (name: string) => name === '[Content_Types].xml' || name.endsWith('.rels');
/** Comments are tied to their answers by the ID of a paragraph. Nowhere else do
 * they lead to anything. */
const hasIds = (name: string) => /^word\/comments/i.test(name);
const HEAD = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\r\n';

function equal(name: string, a: Uint8Array, b: Uint8Array): boolean {
  if (!isXml(name)) return a.length === b.length && a.every((byte, i) => byte === b[i]);
  return same(a, b, hasIds(name)) || (isList(name) && sameList(a, b));
}

export interface Changes {
  /** Parts that are not there any more. */
  gone: string[];
  /** Parts that say something else. */
  other: string[];
  added: string[];
}

export function compare(before: Parts, after: Parts): Changes {
  const [gone, other, added]: [string[], string[], string[]] = [[], [], []];
  for (const [name, part] of before) {
    const now = after.get(name);
    if (!now) gone.push(name);
    else if (!equal(name, part, now)) other.push(name);
  }
  for (const name of after.keys()) if (!before.has(name)) added.push(name);
  return { gone, other, added };
}

/** A file as it was, for everything that is saved from it later. */
export class Original {
  readonly parts: Parts;
  constructor(bytes: Uint8Array) {
    this.parts = unpack(bytes);
  }

  /** Whether whoever made it wants every change to be marked. We cannot do that. */
  get tracks(): boolean {
    const settings = this.parts.get('word/settings.xml');
    const said = settings && /<[\w.-]+:trackRevisions(?:\s[^>]*?:val="([^"]*)")?[^>]*>/.exec(textOf(settings));
    return Boolean(said) && !/^(?:0|false|off)$/i.test(said?.[1] ?? '');
  }

  /** What was saved, with every part that nobody touched as it was before. */
  mend(saved: Uint8Array): Uint8Array {
    const now = unpack(saved);
    const out: Parts = new Map();
    // In the order they were in. Some programs want the list of types first.
    for (const [name, part] of this.parts) {
      const next = now.get(name);
      if (next) out.set(name, equal(name, part, next) ? part : isXml(name) && !isList(name) ? mendXml(part, headed(name, next), hasIds(name)) : headed(name, next));
    }
    for (const [name, part] of now) if (!out.has(name)) out.set(name, headed(name, part));
    // A signature that does not fit makes a file look forged. Word takes it out
    // as well when somebody changes the file.
    const touched = out.size !== this.parts.size || [...out].some(([name, part]) => part !== this.parts.get(name));
    if (touched) unsign(out);
    return pack(out);
  }

  /** What saving would lose, when `saved` was saved before anybody changed
   * anything. In words for people, and empty if it is nothing. */
  losses(saved: Uint8Array): string[] {
    const { gone, other } = compare(this.parts, unpack(saved));
    const out = new Set([...gone, ...other].map(inWords));
    if ([...this.parts.keys()].some(isSignature)) out.add('its signature, which only fits the file as it is');
    return [...out];
  }
}

const isSignature = (name: string) => /^_xmlsignatures\//i.test(name);

function unsign(parts: Parts) {
  const signed = [...parts.keys()].filter(isSignature);
  if (signed.length === 0) return;
  for (const name of signed) parts.delete(name);
  // And whatever says that there is one.
  const without = (name: string, what: RegExp) => {
    const part = parts.get(name);
    if (part) parts.set(name, new TextEncoder().encode(textOf(part).replace(what, '')));
  };
  without('_rels/.rels', /<Relationship\s[^>]*digital-signature\/origin[^>]*?(?:\/>|>\s*<\/Relationship>)/g);
  without('[Content_Types].xml', /<Override\s[^>]*PartName="\/_xmlsignatures\/[^>]*?(?:\/>|>\s*<\/Override>)/gi);
}

/** Some programs do not open XML without its first line. */
function headed(name: string, part: Uint8Array): Uint8Array {
  if (!isXml(name) || /^(?:\xef\xbb\xbf)?\s*<\?xml/.test(String.fromCharCode(...part.subarray(0, 64)))) return part;
  const head = new TextEncoder().encode(HEAD);
  const out = new Uint8Array(head.length + part.length);
  out.set(head);
  out.set(part, head.length);
  return out;
}

const WORDS: readonly [RegExp, string][] = [
  [/^_xmlsignatures\//i, 'its signature, which only fits the file as it is'],
  [/^word\/document\.xml$/i, 'something in the text'],
  [/^word\/(?:header|footer)\d*\.xml$/i, 'something at the top or the bottom of its pages'],
  [/^word\/(?:footnotes|endnotes)\.xml$/i, 'something in its footnotes'],
  [/^word\/(?:comments|people)/i, 'something in its comments'],
  [/^word\/(?:styles|theme)/i, 'something in its styles'],
  [/^word\/numbering\.xml$/i, 'something in its lists'],
  [/^word\/charts\//i, 'something in its charts'],
  [/^word\/diagrams\//i, 'something in its diagrams'],
  [/^word\/media\//i, 'a picture'],
  [/^word\/embeddings\//i, 'a file inside it'],
  [/^word\/fonts?\//i, 'a font inside it'],
  [/^customXml\//i, 'what its forms are filled from'],
  [/^docProps\//i, 'what it says about itself'],
];
function inWords(name: string): string {
  const owner = name.replace(/^(.*?)_rels\/([^/]+)\.rels$/i, '$1$2');
  return WORDS.find(([fits]) => fits.test(owner))?.[1] ?? `the part ${name}`;
}
