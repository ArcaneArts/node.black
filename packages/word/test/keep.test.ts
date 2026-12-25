import assert from 'node:assert/strict';
import { test } from 'node:test';
import { zipSync } from 'fflate';
import { compare, Original } from '../src/keep/keep.ts';
import { mendXml } from '../src/keep/mend.ts';
import { pieces, same } from '../src/keep/xml.ts';
import { pack, type Parts, unpack } from '../src/keep/zip.ts';
import { ALL } from './all.ts';

const utf8 = (text: string) => new TextEncoder().encode(text);
const text = (bytes: Uint8Array | undefined) => new TextDecoder().decode(bytes);
const W = 'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"';
const change = (bytes: Uint8Array, name: string, does: (xml: string) => string) => {
  const parts: Parts = new Map(unpack(bytes));
  const before = text(parts.get(name));
  const after = does(before);
  assert.notEqual(after, before, 'the test changed nothing');
  return pack(parts.set(name, utf8(after)));
};

test('two ways of writing the same are the same', () => {
  const same2 = (a: string, b: string) => same(utf8(a), utf8(b));
  assert.ok(same2(`<w:p ${W} w:a="1" w:b="2"><w:r/></w:p>`, `<?xml version="1.0"?>\n<x:p x:b='2' x:a="&#49;" xmlns:x="http://schemas.openxmlformats.org/wordprocessingml/2006/main">\n  <x:r></x:r><!-- hm -->\n</x:p>`));
  assert.ok(same2('<a><![CDATA[1 < 2]]></a>', '<a>1 &lt; 2</a>'));
});
test('and what is not the same is not', () => {
  const differ = (a: string, b: string) => assert.ok(!same(utf8(a), utf8(b)), `${a} and ${b}`);
  differ(`<w:t ${W} xml:space="preserve"> a</w:t>`, `<w:t ${W}> a</w:t>`);
  differ('<a><b/><c/></a>', '<a><c/><b/></a>');
  differ('<a>x</a>', '<a>y</a>');
  differ('<a b="1"/>', '<a b="2"/>');
  differ('<a b="1"/>', '<a/>');
  differ('<a xmlns="one"/>', '<a xmlns="two"/>');
  differ('<a><b/>x</a>', '<a>x<b/></a>');
  differ('<a><b><c/></b></a>', '<a><b/><c/></a>');
});
test('what is not proper XML is refused', () => {
  for (const bad of ['<a>', '<a></b>', '<a/><b/>', '<a b=1/>', '<x:a/>', '<!DOCTYPE a [<!ENTITY b "c">]><a>&b;</a>', '<a>&b;</a>', 'words', '', '<a/>words']) assert.throws(() => pieces(bad), Error, bad);
});

test('only what was touched is written anew', () => {
  const before = `<?xml version="1.0"?>\r\n<w:body ${W}>\r\n  <!-- one -->\r\n  <w:p  w:a = '1'><w:r><w:t>First</w:t></w:r></w:p>\r\n  <w:p><w:r><w:t>Second</w:t></w:r></w:p>\r\n  <w:p w:z="9" w:a="1"><w:r/></w:p>\r\n</w:body>`;
  const after = `<x:body xmlns:x="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><x:p x:a="1"><x:r><x:t>First</x:t></x:r></x:p><x:p><x:r><x:t>Second one</x:t></x:r></x:p><x:p><x:r><x:t>New</x:t></x:r></x:p><x:p x:a="1" x:z="9"><x:r/></x:p></x:body>`;
  const out = text(mendXml(utf8(before), utf8(after), true));
  assert.ok(out.startsWith(before.slice(0, before.indexOf('<w:p>'))), out);
  assert.ok(out.includes(`<w:p w:z="9" w:a="1"><w:r/></w:p>\r\n</w:body>`), out);
  assert.deepEqual(pieces(out), pieces(after));
});
test('a prefix that means something else in the new text is said again', () => {
  const out = text(mendXml(utf8('<a xmlns:x="one"><x:b/><x:c/></a>'), utf8('<a xmlns:x="two" xmlns:y="one"><y:b/><x:new/><y:c/></a>'), true));
  assert.deepEqual(pieces(out), pieces('<a xmlns:y="one" xmlns:x="two"><y:b/><x:new/><y:c/></a>'));
  assert.ok(out.startsWith('<a xmlns:x="one"><x:b/>'), out);
});
test('many random changes: the result always says what was saved, and keeps the rest', () => {
  let seed = 7;
  const random = (below: number) => { seed = (seed * 48271) % 2147483647; return seed % below; };
  const p = (words: string) => `<w:p w:n="${random(3)}"><w:r><w:rPr><w:b/></w:rPr><w:t>${words}</w:t></w:r></w:p>`;
  for (let round = 0; round < 300; round += 1) {
    const old = Array.from({ length: 1 + random(12) }, () => p(`words ${random(6)}`));
    const now = old.slice();
    for (let i = random(4); i >= 0; i -= 1) {
      const at = random(now.length + 1);
      if (random(3) === 0) now.splice(at, 1); else if (random(2)) now.splice(at, 0, p(`new ${random(9)}`)); else now.splice(at, 1, p(`other ${random(9)}`));
    }
    const wrap = (all: string[], gap: string) => `<w:body ${W}>${all.map((one) => gap + one).join('')}</w:body>`;
    const out = text(mendXml(utf8(wrap(old, '\n  ')), utf8(wrap(now, '')), true));
    assert.deepEqual(pieces(out), pieces(wrap(now, '')), `round ${round}`);
  }
});

test('whatever goes missing is said, in words', () => {
  const bytes = ALL.get('comments') ?? new Uint8Array();
  const original = new Original(bytes);
  assert.deepEqual(original.losses(change(bytes, 'word/comments.xml', (xml) => xml.replace('too early', 'early'))), ['something in its comments']);
  const less: Parts = new Map(unpack(bytes));
  less.delete('word/people.xml');
  less.delete('word/styles.xml');
  assert.deepEqual(original.losses(pack(less)), ['something in its styles', 'something in its comments']);
  // The ID that ties an answer to its comment.
  assert.deepEqual(original.losses(change(bytes, 'word/comments.xml', (xml) => xml.replace('1A2B3C02', '1A2B3C09'))), ['something in its comments']);
});
test('a signature is said to be lost, and is gone once something changed', () => {
  const parts: Parts = new Map(unpack(ALL.get('notes') ?? new Uint8Array()));
  parts.set('_xmlsignatures/origin.sigs', new Uint8Array());
  parts.set('_xmlsignatures/sig1.xml', utf8('<Signature xmlns="http://www.w3.org/2000/09/xmldsig#"/>'));
  parts.set('_rels/.rels', utf8(text(parts.get('_rels/.rels')).replace('</Relationships>', '<Relationship Id="rSig" Type="http://schemas.openxmlformats.org/package/2006/relationships/digital-signature/origin" Target="_xmlsignatures/origin.sigs"/></Relationships>')));
  parts.set('[Content_Types].xml', utf8(text(parts.get('[Content_Types].xml')).replace('</Types>', '<Override PartName="/_xmlsignatures/sig1.xml" ContentType="application/vnd.openxmlformats-package.digital-signature-xmlsignature+xml"/></Types>')));
  const signed = pack(parts);
  const original = new Original(signed);
  assert.deepEqual(original.losses(signed), ['its signature, which only fits the file as it is']);
  assert.deepEqual(compare(original.parts, unpack(original.mend(signed))), { gone: [], other: [], added: [] }, 'nothing changed, so it still fits');
  const after = unpack(original.mend(change(signed, 'word/document.xml', (xml) => xml.replace('winter', 'autumn'))));
  assert.ok(![...after.keys()].some((name) => name.startsWith('_xmlsignatures/')));
  assert.ok(!/signature/i.test(text(after.get('_rels/.rels')) + text(after.get('[Content_Types].xml'))));
  assert.ok(text(after.get('_rels/.rels')).includes('word/document.xml'));
});
test('a file that marks changes is told from one that does not', () => {
  const tracked = ALL.get('tracked') ?? new Uint8Array();
  assert.equal(new Original(tracked).tracks, true);
  assert.equal(new Original(ALL.get('styles') ?? new Uint8Array()).tracks, false);
  assert.equal(new Original(change(tracked, 'word/settings.xml', (xml) => xml.replace('<w:trackRevisions/>', '<w:trackRevisions w:val="0"/>'))).tracks, false);
});
test('a small file that unpacks to something enormous is not unpacked', () => {
  const zeros = new Uint8Array(60 << 20);
  assert.throws(() => unpack(zipSync(Object.fromEntries(Array.from({ length: 8 }, (_, i) => [`word/${i}.bin`, zeros])), { level: 1 })), /too large/);
});
