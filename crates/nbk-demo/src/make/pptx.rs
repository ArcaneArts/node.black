//! Slides for PowerPoint. That program wants a theme, a master and a layout as
//! well, even if nothing on the slides uses them.

use super::office::{HEAD, LINKS, OFFICE, safe, wrap};
use super::zip::zip;
use jiff::civil::Date;
use std::fmt::Write;

const SLIDES: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
const DRAWING: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

/// From the left, from the top, how wide and how high.
const TOP: [u32; 4] = [600_000, 500_000, 10_900_000, 1_200_000];
const BELOW: [u32; 4] = [600_000, 1_900_000, 10_900_000, 4_300_000];

const COLORS: [(&str, &str); 12] = [
    ("dk1", "19191A"),
    ("lt1", "FBFBFA"),
    ("dk2", "24505A"),
    ("lt2", "ECDFB2"),
    ("accent1", "3D74A6"),
    ("accent2", "B0604F"),
    ("accent3", "6FA89E"),
    ("accent4", "F3B27A"),
    ("accent5", "8A4E6D"),
    ("accent6", "5B6070"),
    ("hlink", "3D74A6"),
    ("folHlink", "8A4E6D"),
];

fn link(id: usize, kind: &str, to: &str) -> String {
    format!(r#"<Relationship Id="rId{id}" Type="{OFFICE}/{kind}" Target="{to}"/>"#)
}

fn links(all: &[String]) -> String {
    let all = all.concat();
    format!(r#"{HEAD}<Relationships xmlns="{LINKS}">{all}</Relationships>"#)
}

/// A place for text, and what is in it.
fn shape(id: u32, kind: &str, [x, y, wide, high]: [u32; 4], size: u32, lines: &[&str]) -> String {
    let mut text = String::new();
    for line in lines {
        let line = safe(line);
        let _ = write!(
            text,
            r#"<a:p><a:r><a:rPr lang="en-GB" sz="{size}"/><a:t>{line}</a:t></a:r></a:p>"#
        );
    }
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{kind} {id}"/><p:cNvSpPr/><p:nvPr><p:ph type="{kind}"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{wide}" cy="{high}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/>{text}</p:txBody></p:sp>"#
    )
}

/// Everything on one slide: a title and lines below it.
fn slide(title: &str, lines: &[&str]) -> String {
    let title = shape(2, "title", TOP, 4000, &[title]);
    let lines = shape(3, "body", BELOW, 2400, lines);
    format!(
        r#"<p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{title}{lines}</p:spTree></p:cSld>"#
    )
}

fn theme() -> String {
    let color =
        |(name, hex): &(&str, &str)| format!(r#"<a:{name}><a:srgbClr val="{hex}"/></a:{name}>"#);
    let colors: String = COLORS.iter().map(color).collect();
    let font = r#"<a:latin typeface="Helvetica"/><a:ea typeface=""/><a:cs typeface=""/>"#;
    let fill = r#"<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>"#;
    // Each of these has to be there three times: quiet, normal and loud.
    let fills = fill.repeat(3);
    let edges = format!(r#"<a:ln w="9525">{fill}</a:ln>"#).repeat(3);
    let effects = "<a:effectStyle><a:effectLst/></a:effectStyle>".repeat(3);
    format!(
        r#"{HEAD}<a:theme xmlns:a="{DRAWING}" name="Tidewater"><a:themeElements><a:clrScheme name="Harbor">{colors}</a:clrScheme><a:fontScheme name="Plain"><a:majorFont>{font}</a:majorFont><a:minorFont>{font}</a:minorFont></a:fontScheme><a:fmtScheme name="Plain"><a:fillStyleLst>{fills}</a:fillStyleLst><a:lnStyleLst>{edges}</a:lnStyleLst><a:effectStyleLst>{effects}</a:effectStyleLst><a:bgFillStyleLst>{fills}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>"#
    )
}

/// Slides, each with a title and lines below it.
pub fn pptx(slides: &[(&str, Vec<&str>)], day: Date) -> Vec<u8> {
    let open = format!(r#"xmlns:a="{DRAWING}" xmlns:r="{OFFICE}" xmlns:p="{SLIDES}""#);
    let colors = r#"<p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>"#;
    let same = "<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>";
    let empty = slide("", &[""]);
    let master = format!(
        r#"{HEAD}<p:sldMaster {open}>{empty}{colors}<p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst></p:sldMaster>"#
    );
    let layout = format!(r#"{HEAD}<p:sldLayout {open} type="obj">{empty}{same}</p:sldLayout>"#);
    let to_layout = link(1, "slideLayout", "../slideLayouts/slideLayout1.xml");
    let to_theme = link(2, "theme", "../theme/theme1.xml");
    let to_master = link(1, "slideMaster", "../slideMasters/slideMaster1.xml");

    // Every file: its name, what kind it is, what is in it, and what it uses.
    let mut files = vec![
        ("ppt/theme/theme1.xml".to_owned(), "theme", theme(), vec![]),
        (
            "ppt/slideMasters/slideMaster1.xml".to_owned(),
            "presentationml.slideMaster",
            master,
            vec![to_layout.clone(), to_theme],
        ),
        (
            "ppt/slideLayouts/slideLayout1.xml".to_owned(),
            "presentationml.slideLayout",
            layout,
            vec![to_master],
        ),
    ];
    let mut list = String::new();
    let mut uses = vec![link(1, "slideMaster", "slideMasters/slideMaster1.xml")];
    for (n, (title, lines)) in slides.iter().enumerate() {
        let n = n + 1;
        let _ = write!(list, r#"<p:sldId id="{}" r:id="rId{}"/>"#, 255 + n, n + 1);
        uses.push(link(n + 1, "slide", &format!("slides/slide{n}.xml")));
        let one = slide(title, lines);
        files.push((
            format!("ppt/slides/slide{n}.xml"),
            "presentationml.slide",
            format!("{HEAD}<p:sld {open}>{one}{same}</p:sld>"),
            vec![to_layout.clone()],
        ));
    }
    let kinds = files.iter().map(|(name, kind, ..)| (name.as_str(), *kind));
    let kinds: Vec<_> = kinds.collect();
    let (types, first) = wrap(
        "ppt/presentation.xml",
        "presentationml.presentation",
        &kinds,
    );
    let show = format!(
        r#"{HEAD}<p:presentation {open}><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst><p:sldIdLst>{list}</p:sldIdLst><p:sldSz cx="12192000" cy="6858000"/><p:notesSz cx="6858000" cy="9144000"/></p:presentation>"#
    );
    let mut all = vec![
        ("[Content_Types].xml".to_owned(), types),
        ("_rels/.rels".to_owned(), first),
    ];
    let show = ("ppt/presentation.xml".to_owned(), "", show, uses);
    for (name, _, text, uses) in files.into_iter().chain([show]) {
        if !uses.is_empty() {
            let (folder, file) = name.rsplit_once('/').unwrap_or_default();
            all.push((format!("{folder}/_rels/{file}.rels"), links(&uses)));
        }
        all.push((name, text));
    }
    let all: Vec<(&str, &[u8])> = all
        .iter()
        .map(|(name, text)| (name.as_str(), text.as_bytes()))
        .collect();
    zip(&all, day)
}
