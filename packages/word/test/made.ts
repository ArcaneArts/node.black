// Word files made here, each with something in it that is easy to lose. The
// people and places are made up.

import { deflateSync } from 'node:zlib';
import { crc32 } from 'node:zlib';
import { pack } from '../src/keep/zip.ts';

const NS = 'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml" xmlns:w15="http://schemas.microsoft.com/office/word/2012/wordml" xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:x="urn:harbor:notes" mc:Ignorable="w14 w15 x"';
const HEAD = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n';
const REL = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships';
const WML = 'application/vnd.openxmlformats-officedocument.wordprocessingml';

export const t = (text: string, look = '') => `<w:r>${look ? `<w:rPr>${look}</w:rPr>` : ''}<w:t xml:space="preserve">${text}</w:t></w:r>`;
export const p = (inside: string, look = '') => `<w:p>${look ? `<w:pPr>${look}</w:pPr>` : ''}${inside}</w:p>`;
const PAGE = '<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr>';
const style = (id: string, name: string, look: string, more = '') => `<w:style w:type="paragraph" w:styleId="${id}"><w:name w:val="${name}"/><w:basedOn w:val="Normal"/><w:qFormat/>${more}<w:rPr>${look}</w:rPr></w:style>`;
const STYLES = `<w:styles ${NS}><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:cs="Arial"/><w:sz w:val="22"/><w:lang w:val="en-GB" w:bidi="ar-SA"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="259" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:latentStyles w:defLockedState="0" w:count="376"><w:lsdException w:name="Normal" w:qFormat="1"/></w:latentStyles><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style><w:style w:type="character" w:default="1" w:styleId="DefaultParagraphFont"><w:name w:val="Default Paragraph Font"/><w:uiPriority w:val="1"/><w:semiHidden/></w:style>${[1, 2, 3].map((n) => style(`Heading${n}`, `heading ${n}`, `<w:b/><w:sz w:val="${36 - n * 4}"/>`, `<w:next w:val="Normal"/><w:pPr><w:keepNext/><w:outlineLvl w:val="${n - 1}"/></w:pPr>`)).join('')}${style('Harbor', 'Harbor Notice', '<w:i/><w:color w:val="1F6F8B" w:themeColor="accent1" w:themeShade="BF"/>', '<w:pPr><w:pBdr><w:left w:val="double" w:sz="12" w:space="8" w:color="1F6F8B"/></w:pBdr><w:shd w:val="pct10" w:color="auto" w:fill="E8F4F8"/></w:pPr>')}<w:style w:type="table" w:styleId="Berths"><w:name w:val="Berths"/><w:tblPr><w:tblStyleRowBandSize w:val="1"/><w:tblBorders><w:insideH w:val="single" w:sz="4" w:color="888888"/></w:tblBorders></w:tblPr><w:tblStylePr w:type="firstRow"><w:rPr><w:b/></w:rPr></w:tblStylePr></w:style></w:styles>`;
const SETTINGS = (more = '') => `<w:settings ${NS}><w:zoom w:percent="110"/>${more}<w:defaultTabStop w:val="708"/><w:compat><w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="15"/></w:compat><w:rsids><w:rsidRoot w:val="00AB12CD"/><w:rsid w:val="00AB12CD"/></w:rsids><w:themeFontLang w:val="en-GB"/></w:settings>`;

interface More {
  /** A part, with its type, and how the document points to it. */
  [name: string]: { is: string; type?: string; rel?: string; id?: string; rels?: string };
}

const bytesOf = (text: string) => new TextEncoder().encode(text);
const binary = new Map<string, Uint8Array>();

/** A whole file around a body. */
function file(body: string, more: More = {}, { settings = '', section = PAGE, links = '' } = {}): Uint8Array {
  const parts = new Map<string, Uint8Array>();
  const all: More = {
    'word/styles.xml': { is: STYLES, type: `${WML}.styles+xml`, rel: `${REL}/styles`, id: 'rStyles' },
    'word/settings.xml': { is: SETTINGS(settings), type: `${WML}.settings+xml`, rel: `${REL}/settings`, id: 'rSettings' },
    ...more,
  };
  const types = Object.entries(all).flatMap(([name, one]) => (one.type ? [`<Override PartName="/${name}" ContentType="${one.type}"/>`] : []));
  const rels = Object.entries(all).flatMap(([name, one]) => (one.rel ? [`<Relationship Id="${one.id}" Type="${one.rel}" Target="${name.startsWith('word/') ? name.slice(5) : `../${name}`}"/>`] : []));
  const put = (name: string, text: string) => parts.set(name, binary.get(text) ?? bytesOf(text.startsWith('<') && !text.startsWith('<?') ? HEAD + text : text));
  put('[Content_Types].xml', `<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="bin" ContentType="application/vnd.openxmlformats-officedocument.oleObject"/><Default Extension="odttf" ContentType="application/vnd.openxmlformats-officedocument.obfuscatedFont"/><Default Extension="html" ContentType="text/html"/><Override PartName="/word/document.xml" ContentType="${WML}.document.main+xml"/>${types.join('')}</Types>`);
  put('_rels/.rels', `<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="${REL}/officeDocument" Target="word/document.xml"/></Relationships>`);
  put('word/document.xml', `<w:document ${NS}><w:body>${body}${section}</w:body></w:document>`);
  put('word/_rels/document.xml.rels', `<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">${rels.join('')}${links}</Relationships>`);
  for (const [name, one] of Object.entries(all)) {
    put(name, one.is);
    if (one.rels) put(name.replace(/([^/]+)$/, '_rels/$1.rels'), `<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">${one.rels}</Relationships>`);
  }
  return pack(parts);
}

/** Bytes that go in as they are, under a name to use as `is`. */
function raw(name: string, bytes: Uint8Array): string {
  binary.set(name, bytes);
  return name;
}

/** A picture of one color. */
export function png(wide: number, high: number, [r, g, b]: readonly [number, number, number]): Uint8Array {
  const row = Buffer.concat([Buffer.from([0]), Buffer.from(Array.from({ length: wide }, () => [r, g, b]).flat())]);
  const chunk = (name: string, data: Uint8Array) => {
    const body = Buffer.concat([Buffer.from(name), data]);
    const out = Buffer.alloc(body.length + 8);
    out.writeUInt32BE(data.length);
    body.copy(out, 4);
    out.writeUInt32BE(crc32(body), body.length + 4);
    return out;
  };
  const head = Buffer.alloc(13);
  head.writeUInt32BE(wide);
  head.writeUInt32BE(high, 4);
  head.set([8, 2, 0, 0, 0], 8);
  return Uint8Array.from(Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', head), chunk('IDAT', deflateSync(Buffer.concat(Array.from({ length: high }, () => row)))), chunk('IEND', Buffer.alloc(0))]));
}

const field = (code: string, shown: string) => `<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> ${code} </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>${t(shown)}<w:r><w:fldChar w:fldCharType="end"/></w:r>`;
const picture = (id: number, rel: string, anchored = false) => {
  const inside = `<wp:docPr id="${id}" name="Picture ${id}" descr="The north pier at low tide" title="Pier"/><wp:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect="1"/></wp:cNvGraphicFramePr><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="${id}" name="pier.png"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip ${rel}><a:alphaModFix amt="85000"/></a:blip><a:srcRect l="5000" r="5000"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm rot="600000"><a:off x="0" y="0"/><a:ext cx="1440000" cy="720000"/></a:xfrm><a:prstGeom prst="roundRect"><a:avLst/></a:prstGeom><a:ln w="12700"><a:solidFill><a:srgbClr val="1F6F8B"/></a:solidFill></a:ln></pic:spPr></pic:pic></a:graphicData></a:graphic>`;
  const extent = '<wp:extent cx="1440000" cy="720000"/>';
  return `<w:r><w:drawing>${anchored ? `<wp:anchor distT="0" distB="0" distL="114300" distR="114300" simplePos="0" relativeHeight="251658240" behindDoc="0" locked="1" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="column"><wp:posOffset>2700000</wp:posOffset></wp:positionH><wp:positionV relativeFrom="paragraph"><wp:posOffset>90000</wp:posOffset></wp:positionV>${extent}<wp:effectExtent l="0" t="0" r="0" b="0"/><wp:wrapTight wrapText="bothSides"><wp:wrapPolygon edited="0"><wp:start x="0" y="0"/><wp:lineTo x="0" y="21600"/><wp:lineTo x="21600" y="21600"/><wp:lineTo x="0" y="0"/></wp:wrapPolygon></wp:wrapTight>${inside}</wp:anchor>` : `<wp:inline distT="0" distB="0" distL="0" distR="0">${extent}${inside}</wp:inline>`}</w:drawing></w:r>`;
};
const cell = (inside: string, look = '') => `<w:tc><w:tcPr><w:tcW w:w="2400" w:type="dxa"/>${look}</w:tcPr>${inside}</w:tc>`;
const by = (id: number) => `w:id="${id}" w:author="Dana Reyes" w:date="2026-12-01T09:30:00Z"`;
const sdt = (look: string, inside: string) => `<w:sdt><w:sdtPr>${look}</w:sdtPr><w:sdtContent>${inside}</w:sdtContent></w:sdt>`;
const START = p(t('Harbor plan for the winter'), '<w:pStyle w:val="Heading1"/>');

/** Each has the word `winter` in its first line, for changing it. */
export const MADE: Readonly<Record<string, () => Uint8Array>> = {
  styles: () => file(START + p(t('A notice in a style of its own'), '<w:pStyle w:val="Harbor"/>') + p(t('Bold', '<w:b/>') + t(' and wide', '<w:spacing w:val="40"/><w:w w:val="120"/><w:kern w:val="28"/>') + t(' and glowing', '<w14:glow w14:rad="63500"><w14:srgbClr w14:val="1F6F8B"><w14:alpha w14:val="60000"/></w14:srgbClr></w14:glow>') + t(' and hidden', '<w:vanish/>') + t(' small', '<w:smallCaps/><w:position w:val="6"/><w:u w:val="wave" w:color="AA3300"/><w:em w:val="dot"/>'), '<w:keepLines/><w:widowControl w:val="0"/><w:tabs><w:tab w:val="decimal" w:leader="dot" w:pos="5000"/></w:tabs><w:spacing w:before="240" w:line="360" w:lineRule="exact"/><w:ind w:left="720" w:hanging="360"/><w:jc w:val="both"/>') + p(`<w:r><w:t>one</w:t><w:tab/><w:t>two</w:t><w:br/><w:t>three</w:t><w:softHyphen/><w:noBreakHyphen/><w:sym w:font="Wingdings" w:char="F0FC"/><w:br w:type="page"/></w:r>`)),
  lists: () => file(START + [['0', 'Clear the pier'], ['1', 'Ask the ferry line'], ['2', 'By phone'], ['0', 'Paint the hall']].map(([level, text]) => p(t(text ?? ''), `<w:numPr><w:ilvl w:val="${level}"/><w:numId w:val="1"/></w:numPr>`)).join('') + p(t('It starts again at five'), '<w:numPr><w:ilvl w:val="0"/><w:numId w:val="2"/></w:numPr>') + p(t('A point'), '<w:numPr><w:ilvl w:val="0"/><w:numId w:val="3"/></w:numPr>'), {
    'word/numbering.xml': { type: `${WML}.numbering+xml`, rel: `${REL}/numbering`, id: 'rNumbers', is: `<w:numbering ${NS}><w:abstractNum w:abstractNumId="0" w15:restartNumberingAfterBreak="0"><w:nsid w:val="1A2B3C4D"/><w:multiLevelType w:val="multilevel"/>${['%1.', '%1.%2', '(%3)'].map((shown, i) => `<w:lvl w:ilvl="${i}"><w:start w:val="1"/><w:numFmt w:val="${['decimal', 'decimal', 'lowerRoman'][i]}"/><w:lvlText w:val="${shown}"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="${720 * (i + 1)}" w:hanging="360"/></w:pPr></w:lvl>`).join('')}</w:abstractNum><w:abstractNum w:abstractNumId="1"><w:multiLevelType w:val="hybridMultilevel"/><w:lvl w:ilvl="0" w:tplc="04090001"><w:start w:val="1"/><w:numFmt w:val="bullet"/><w:lvlText w:val="\uf0b7"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr><w:rPr><w:rFonts w:ascii="Symbol" w:hAnsi="Symbol" w:hint="default"/></w:rPr></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="0"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="5"/></w:lvlOverride></w:num><w:num w:numId="3"><w:abstractNumId w:val="1"/></w:num></w:numbering>` },
  }),
  tables: () => file(START + `<w:tbl><w:tblPr><w:tblStyle w:val="Berths"/><w:tblW w:w="5000" w:type="pct"/><w:tblLook w:val="04A0" w:firstRow="1" w:noVBand="1"/><w:tblCaption w:val="Berths"/></w:tblPr><w:tblGrid><w:gridCol w:w="2400"/><w:gridCol w:w="2400"/><w:gridCol w:w="2400"/></w:tblGrid><w:tr w:rsidR="00AB12CD"><w:trPr><w:cantSplit/><w:trHeight w:val="500" w:hRule="exact"/><w:tblHeader/></w:trPr>${cell(p(t('Berths this month')), '<w:gridSpan w:val="2"/><w:shd w:val="clear" w:color="auto" w:fill="E8F4F8"/>')}${cell(p(t('Who')), '<w:vAlign w:val="center"/><w:textDirection w:val="btLr"/>')}</w:tr><w:tr>${cell(p(t('North pier')), '<w:vMerge w:val="restart"/>')}${cell(p(t('Mon')))}${cell(p(t('Sam')))}</w:tr><w:tr>${cell(p(''), '<w:vMerge/>')}${cell(p(t('Tue')))}${cell(`<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/><w:tblCellMar><w:left w:w="50" w:type="dxa"/></w:tblCellMar></w:tblPr><w:tblGrid><w:gridCol w:w="1000"/></w:tblGrid><w:tr>${cell(p(t('A table in a table')))}</w:tr></w:tbl>${p('')}`)}</w:tr></w:tbl>` + p(t('After the table'))),
  pictures: () => file(START + p(picture(1, 'r:embed="rPic"')) + p(t('Beside the picture') + picture(2, 'r:embed="rPic"', true)) + p(t('One from outside ') + picture(3, 'r:link="rAway"')), {
    'word/media/image1.png': { is: raw('picture', png(60, 30, [31, 111, 139])), rel: `${REL}/image`, id: 'rPic' },
  }, { links: `<Relationship Id="rAway" Type="${REL}/image" Target="http://outside.invalid/tracker.png" TargetMode="External"/>` }),
  sections: () => file(START + p(t('The last line on tall paper'), '<w:sectPr><w:headerReference w:type="default" r:id="rTop"/><w:headerReference w:type="first" r:id="rFirst"/><w:footerReference w:type="even" r:id="rFoot"/><w:footerReference w:type="default" r:id="rFoot"/><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/><w:pgNumType w:fmt="lowerRoman" w:start="3"/><w:titlePg/></w:sectPr>') + p(t('Now it is wide and has two columns')), {
    'word/header1.xml': { is: `<w:hdr ${NS}>${p(t('Harbor office') + field('PAGE \\* MERGEFORMAT', '3'))}</w:hdr>`, type: `${WML}.header+xml`, rel: `${REL}/header`, id: 'rTop' },
    'word/header2.xml': { is: `<w:hdr ${NS}>${p(t('Only on the first page'))}</w:hdr>`, type: `${WML}.header+xml`, rel: `${REL}/header`, id: 'rFirst' },
    'word/footer1.xml': { is: `<w:ftr ${NS}>${p(t('Page ') + field('NUMPAGES', '2'), '<w:jc w:val="center"/>')}</w:ftr>`, type: `${WML}.footer+xml`, rel: `${REL}/footer`, id: 'rFoot' },
  }, { settings: '<w:evenAndOddHeaders/>', section: '<w:sectPr><w:type w:val="nextPage"/><w:pgSz w:w="15840" w:h="12240" w:orient="landscape" w:code="1"/><w:pgMar w:top="720" w:right="720" w:bottom="720" w:left="720" w:header="300" w:footer="300" w:gutter="200"/><w:pgBorders w:offsetFrom="page"><w:top w:val="single" w:sz="4" w:space="24" w:color="auto"/></w:pgBorders><w:lnNumType w:countBy="5"/><w:cols w:num="2" w:space="720" w:sep="1"/><w:docGrid w:linePitch="360"/></w:sectPr>' }),
  notes: () => file(START + p(t('The tide is late') + '<w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:footnoteReference w:id="1"/></w:r>' + t(' this year') + '<w:r><w:endnoteReference w:id="1"/></w:r>'), Object.fromEntries((['footnote', 'endnote'] as const).map((kind) => [`word/${kind}s.xml`, { is: `<w:${kind}s ${NS}><w:${kind} w:type="separator" w:id="-1">${p('<w:r><w:separator/></w:r>')}</w:${kind}><w:${kind} w:type="continuationSeparator" w:id="0">${p('<w:r><w:continuationSeparator/></w:r>')}</w:${kind}><w:${kind} w:id="1">${p(`<w:r><w:${kind}Ref/></w:r>` + t(' Measured at the north pier.'))}</w:${kind}></w:${kind}s>`, type: `${WML}.${kind}s+xml`, rel: `${REL}/${kind}s`, id: `r${kind}` }]))),
  comments: () => file(START + p(`<w:commentRangeStart w:id="0"/><w:commentRangeStart w:id="1"/>${t('Close the pier in January')}<w:commentRangeEnd w:id="0"/><w:r><w:commentReference w:id="0"/></w:r><w:commentRangeEnd w:id="1"/><w:r><w:commentReference w:id="1"/></w:r>`), {
    'word/comments.xml': { is: `<w:comments ${NS}><w:comment ${by(0)} w:initials="DR"><w:p w14:paraId="1A2B3C01">${t('Is that not too early?')}</w:p></w:comment><w:comment w:id="1" w:author="Sam Okafor" w:date="2026-12-01T10:00:00Z" w:initials="SO"><w:p w14:paraId="1A2B3C02">${t('The ferry line agreed.', '<w:b/>')}</w:p></w:comment></w:comments>`, type: `${WML}.comments+xml`, rel: `${REL}/comments`, id: 'rSaid' },
    'word/commentsExtended.xml': { is: `<w15:commentsEx ${NS}><w15:commentEx w15:paraId="1A2B3C01" w15:done="1"/><w15:commentEx w15:paraId="1A2B3C02" w15:paraIdParent="1A2B3C01" w15:done="1"/></w15:commentsEx>`, type: `${WML}.commentsExtended+xml`, rel: 'http://schemas.microsoft.com/office/2011/relationships/commentsExtended', id: 'rMore' },
    'word/people.xml': { is: `<w15:people ${NS}><w15:person w15:author="Dana Reyes"><w15:presenceInfo w15:providerId="None" w15:userId="Dana Reyes"/></w15:person></w15:people>`, type: `${WML}.people+xml`, rel: 'http://schemas.microsoft.com/office/2011/relationships/people', id: 'rPeople' },
  }),
  tracked: () => file(START + p(`${t('We ')}<w:del ${by(1)}><w:r><w:delText>might</w:delText></w:r></w:del><w:ins ${by(2)}>${t('will')}</w:ins>${t(' repair the hall')}`, `<w:rPr><w:ins ${by(3)}/></w:rPr>`) + `<w:p><w:moveFromRangeStart ${by(4)} w:name="move1"/><w:moveFrom ${by(5)}>${t('A sentence that moved.')}</w:moveFrom><w:moveFromRangeEnd w:id="4"/></w:p>` + p(t('In between')) + `<w:p><w:moveToRangeStart ${by(6)} w:name="move1"/><w:moveTo ${by(7)}>${t('A sentence that moved.')}</w:moveTo><w:moveToRangeEnd w:id="6"/></w:p>` + p(t('Now it is bold', `<w:b/><w:rPrChange ${by(8)}><w:rPr><w:i/></w:rPr></w:rPrChange>`), `<w:jc w:val="center"/><w:pPrChange ${by(9)}><w:pPr><w:jc w:val="left"/></w:pPr></w:pPrChange>`) + `<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid><w:gridCol w:w="2400"/></w:tblGrid><w:tr><w:trPr><w:ins ${by(10)}/></w:trPr>${cell(p(t('A new row')))}</w:tr></w:tbl>` + p(t('End')), {}, { settings: '<w:trackRevisions/>' }),
  fields: () => file(sdt('<w:docPartObj><w:docPartGallery w:val="Table of Contents"/><w:docPartUnique/></w:docPartObj>', p('<w:r><w:fldChar w:fldCharType="begin" w:dirty="true"/></w:r><w:r><w:instrText xml:space="preserve"> TOC \\o "1-3" \\h \\z \\u </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:hyperlink w:anchor="_Toc1" w:history="1">' + t('Harbor plan') + '<w:r><w:tab/></w:r>' + field('PAGEREF _Toc1 \\h', '1') + '</w:hyperlink>') + p('<w:r><w:fldChar w:fldCharType="end"/></w:r>')) + `<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:bookmarkStart w:id="0" w:name="_Toc1"/>${t('Harbor plan for the winter')}<w:bookmarkEnd w:id="0"/></w:p>` + p(t('Today is ') + field('DATE \\@ "d MMMM yyyy"', '1 December 2026') + t(' by ') + `<w:fldSimple w:instr=" AUTHOR ">${t('Dana')}</w:fldSimple>` + t(', see ') + field('REF _Toc1 \\h', 'Harbor plan') + `<w:hyperlink r:id="rLink" w:tooltip="The ferry line">${t('the ferry line', '<w:u w:val="single"/>')}</w:hyperlink>`) + p('<w:r><w:fldChar w:fldCharType="begin"><w:ffData><w:name w:val="Agreed"/><w:enabled/><w:checkBox><w:sizeAuto/><w:default w:val="1"/></w:checkBox></w:ffData></w:fldChar></w:r><w:r><w:instrText> FORMCHECKBOX </w:instrText></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>' + t(' Agreed')), {}, { links: `<Relationship Id="rLink" Type="${REL}/hyperlink" Target="https://ferry.example/times?from=north&amp;to=south" TargetMode="External"/>` }),
  controls: () => file(START + sdt('<w:alias w:val="Client"/><w:tag w:val="client"/><w:id w:val="1001"/><w:lock w:val="sdtLocked"/><w:dataBinding w:prefixMappings="xmlns:h=\'urn:harbor:case\'" w:xpath="/h:case[1]/h:client[1]" w:storeItemID="{11111111-2222-3333-4444-555555555555}"/><w:text/>', p(t('Northwind Ferries'))) + p(t('Status: ') + sdt('<w:id w:val="1002"/><w:dropDownList w:lastValue="2"><w:listItem w:displayText="Open" w:value="1"/><w:listItem w:displayText="Closed" w:value="2"/></w:dropDownList>', t('Closed')) + t(' since ') + sdt('<w:id w:val="1003"/><w:date w:fullDate="2026-12-01T00:00:00Z"><w:dateFormat w:val="d MMM yyyy"/><w:lid w:val="en-GB"/><w:storeMappedDataAs w:val="dateTime"/><w:calendar w:val="gregorian"/></w:date>', t('1 Dec 2026')) + sdt('<w:id w:val="1004"/><w14:checkbox><w14:checked w14:val="1"/><w14:checkedState w14:val="2612" w14:font="MS Gothic"/><w14:uncheckedState w14:val="2610" w14:font="MS Gothic"/></w14:checkbox>', t('☒'))) + sdt('<w:id w:val="1005"/><w15:repeatingSection/>', sdt('<w:id w:val="1006"/><w15:repeatingSectionItem/>', p(t('An item that can be repeated')))), {
    'customXml/item1.xml': { is: '<h:case xmlns:h="urn:harbor:case"><h:client>Northwind Ferries</h:client><h:secret kept="yes"/></h:case>', rel: `${REL}/customXml`, id: 'rCase', rels: `<Relationship Id="rId1" Type="${REL}/customXmlProps" Target="itemProps1.xml"/>` },
    'customXml/itemProps1.xml': { is: '<ds:datastoreItem ds:itemID="{11111111-2222-3333-4444-555555555555}" xmlns:ds="http://schemas.openxmlformats.org/officeDocument/2006/customXml"><ds:schemaRefs><ds:schemaRef ds:uri="urn:harbor:case"/></ds:schemaRefs></ds:datastoreItem>', type: 'application/vnd.openxmlformats-officedocument.customXmlProperties+xml' },
  }),
  fonts: () => file(START + p(t('In a font of our own', '<w:rFonts w:ascii="Harbor Sans" w:hAnsi="Harbor Sans"/>')), {
    'word/fontTable.xml': { is: `<w:fonts ${NS}><w:font w:name="Harbor Sans"><w:altName w:val="Harbour Sans"/><w:panose1 w:val="020B0604020202020204"/><w:charset w:val="00"/><w:family w:val="swiss"/><w:pitch w:val="variable"/><w:embedRegular r:id="rId1" w:fontKey="{A1B2C3D4-0000-4000-8000-1234567890AB}" w:subsetted="1"/></w:font></w:fonts>`, type: `${WML}.fontTable+xml`, rel: `${REL}/fontTable`, id: 'rFonts', rels: `<Relationship Id="rId1" Type="${REL}/font" Target="fonts/font1.odttf"/>` },
    'word/fonts/font1.odttf': { is: raw('font', Uint8Array.from({ length: 5000 }, (_, i) => (i * 73 + (i >> 5)) & 255)) },
  }, { settings: '<w:embedTrueTypeFonts/><w:saveSubsetFonts/>' }),
  rtl: () => file(START + p(t('خطة الميناء لفصل الشتاء', '<w:rFonts w:cs="Arial"/><w:bCs/><w:szCs w:val="28"/><w:rtl/><w:lang w:bidi="ar-EG"/>'), '<w:bidi/><w:jc w:val="start"/>') + p(t('תוכנית הנמל ', '<w:rtl/><w:lang w:bidi="he-IL"/>') + t('2026', '<w:rtl/>') + '<w:bdo w:val="ltr">' + t('ABC') + '</w:bdo><w:dir w:val="rtl">' + t('שלום', '<w:rtl/>') + '</w:dir>', '<w:bidi/>') + `<w:tbl><w:tblPr><w:bidiVisual/><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid><w:gridCol w:w="2400"/><w:gridCol w:w="2400"/></w:tblGrid><w:tr>${cell(p(t('أول', '<w:rtl/>'), '<w:bidi/>'))}${cell(p(t('ثان', '<w:rtl/>'), '<w:bidi/>'))}</w:tr></w:tbl>` + p('<w:r><w:ruby><w:rubyPr><w:rubyAlign w:val="distributeSpace"/><w:hps w:val="10"/><w:hpsRaise w:val="18"/><w:hpsBaseText w:val="21"/><w:lid w:val="ja-JP"/></w:rubyPr><w:rt>' + t('みなと') + '</w:rt><w:rubyBase>' + t('港') + '</w:rubyBase></w:ruby></w:r>')),
  equations: () => file(START + p(t('The load is ') + '<m:oMath><m:f><m:fPr><m:type m:val="bar"/></m:fPr><m:num><m:r><w:rPr><w:rFonts w:ascii="Cambria Math" w:hAnsi="Cambria Math"/></w:rPr><m:t>F</m:t></m:r></m:num><m:den><m:sSup><m:e><m:r><m:t>r</m:t></m:r></m:e><m:sup><m:r><m:t>2</m:t></m:r></m:sup></m:sSup></m:den></m:f></m:oMath>' + t(' at most')) + p('<m:oMathPara><m:oMathParaPr><m:jc m:val="center"/></m:oMathParaPr><m:oMath><m:nary><m:naryPr><m:chr m:val="∑"/><m:limLoc m:val="undOvr"/></m:naryPr><m:sub><m:r><m:t>i=1</m:t></m:r></m:sub><m:sup><m:r><m:t>n</m:t></m:r></m:sup><m:e><m:r><m:t> x</m:t></m:r></m:e></m:nary></m:oMath></m:oMathPara>')),
  unknown: () => file(START.replace('<w:p>', '<w:p x:by="crane" w14:paraId="77777777">') + '<!-- left by some program --><?harbor keep="this"?>' + p(`<w:r><w:t><![CDATA[Ropes & <chains>]]></w:t></w:r><x:mark kind="tide"><x:level>3.2</x:level></x:mark>` + `<w:smartTag w:uri="urn:harbor" w:element="place">${t('Pier 4')}</w:smartTag>`) + p(`<w:r><mc:AlternateContent><mc:Choice xmlns:next="urn:harbor:next" Requires="next"><next:crane height="40"/></mc:Choice><mc:Fallback><w:pict><v:rect id="old" style="width:90pt;height:30pt" fillcolor="#1F6F8B" o:gfxdata="AAAA"><v:textbox><w:txbxContent>${p(t('Words in a shape'))}</w:txbxContent></v:textbox></v:rect></w:pict></mc:Fallback></mc:AlternateContent></w:r>`) + '<w:altChunk r:id="rChunk"/>' + p('<w:r><w:object w:dxaOrig="1440" w:dyaOrig="720"><v:shape id="_x0000_i1025" style="width:72pt;height:36pt" o:ole=""><v:imagedata r:id="rPic" o:title=""/></v:shape><o:OLEObject Type="Embed" ProgID="Excel.Sheet.12" ShapeID="_x0000_i1025" DrawAspect="Content" ObjectID="_1" r:id="rOld"/></w:object></w:r>'), {
    'word/media/image1.png': { is: raw('picture', png(60, 30, [31, 111, 139])), rel: `${REL}/image`, id: 'rPic' },
    'word/chunk.html': { is: 'text <b>from a page</b>', rel: `${REL}/aFChunk`, id: 'rChunk' },
    'word/embeddings/old.bin': { is: raw('old', Uint8Array.from({ length: 3000 }, (_, i) => (i * 31) & 255)), rel: `${REL}/oleObject`, id: 'rOld' },
    'word/harbor.xml': { is: '<tide xmlns="urn:harbor:tide" high="3.2"><!-- a note --> <low> 0.4 </low></tide>', type: 'application/x-harbor+xml', rel: 'urn:harbor:relation', id: 'rTide' },
  }),
};

/** Made by somebody who wants to know who opens it, or to run something. */
export const awful = (): Uint8Array => file(START
  + p(`<w:hyperlink r:id="rScript">${t('Press here')}</w:hyperlink>`)
  + p(picture(1, 'r:link="rAway"') + picture(2, 'r:embed="rDrawn"'))
  + p(field('INCLUDEPICTURE "http://outside.invalid/field.png" \\d', 'a picture') + field('DDEAUTO c:\\\\windows\\\\system32\\\\cmd.exe "/k calc"', 'a program') + field('HYPERLINK "javascript:globalThis.ran=1"', 'a link'))
  + p(t('&lt;script&gt;globalThis.ran=1&lt;/script&gt;&lt;img src=x onerror="globalThis.ran=1"&gt;'))
  + p('<w:r><w:pict><v:shape style="width:90pt;height:30pt" href="javascript:globalThis.ran=1"><v:imagedata r:id="rAway" src="http://outside.invalid/vml.png"/></v:shape></w:pict></w:r>')
  + '<w:altChunk r:id="rChunk"/>', {
  'word/chunk.html': { is: raw('awful', bytesOf('<script>globalThis.ran=1</script><img src="http://outside.invalid/chunk.png" onerror="globalThis.ran=1">')), rel: `${REL}/aFChunk`, id: 'rChunk' },
  'word/media/drawn.svg': { is: '<svg xmlns="http://www.w3.org/2000/svg" onload="globalThis.ran=1"><script>globalThis.ran=1</script><image href="http://outside.invalid/svg.png"/></svg>', type: 'image/svg+xml', rel: `${REL}/image`, id: 'rDrawn' },
  'word/fontTable.xml': { is: `<w:fonts ${NS}><w:font w:name="Away"><w:embedRegular r:id="rId1" w:fontKey="{A1B2C3D4-0000-4000-8000-1234567890AB}"/></w:font></w:fonts>`, type: `${WML}.fontTable+xml`, rel: `${REL}/fontTable`, id: 'rFonts', rels: `<Relationship Id="rId1" Type="${REL}/font" Target="http://outside.invalid/font.ttf" TargetMode="External"/>` },
}, {
  settings: '<w:attachedTemplate r:id="rId1"/>',
  links: `<Relationship Id="rAway" Type="${REL}/image" Target="http://outside.invalid/tracker.png" TargetMode="External"/><Relationship Id="rScript" Type="${REL}/hyperlink" Target="javascript:globalThis.ran=1" TargetMode="External"/>`,
});
