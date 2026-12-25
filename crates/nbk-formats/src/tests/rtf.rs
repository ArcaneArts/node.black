use crate::doc::{Block, Document};
use crate::{Error, markdown, notebook, rtf};

/// As TextEdit writes it.
pub const NOTE: &str = r#"{\rtf1\ansi\ansicpg1252\cocoartf2822
{\fonttbl\f0\fswiss\fcharset0 Helvetica;\f1\fnil\fcharset128 HiraginoSans-W3;}
{\colortbl;\red255\green255\blue255;\red0\green0\blue0;}
{\*\expandedcolortbl;;\cssrgb\c0\c0\c0;}
{\*\listtable{\list\listtemplateid1{\listlevel\levelnfc23{\leveltext\leveltemplateid1\'01\uc0\u8226 ;}{\levelnumbers;}\fi-360\li720\lin720 }{\listname ;}\listid1}}
{\info{\title Plans f\'fcr 2027}{\author Sam}}
\pard\tx720\pardirnatural\partightenfactor0
\f0\fs24 \cf0 We open on \b Friday\b0 , and \i not\i0  on Monday.\
Read {\field{\*\fldinst{HYPERLINK "https://bakery.example/a?b=1"}}{\fldrslt the site}} \'97 it\'92s new \uc0\u55357 \u56832 .\
{\field{\*\fldinst{HYPERLINK "javascript:alert(1)"}}{\fldrslt No link}}\
\pard\tx220\tx720\fi-720\li720\partightenfactor0
\ls1\ilvl0\cf0 {\listtext	\uc0\u8226 	}Flour\
{\listtext	\uc0\u8226 	}Eggs {\v Dear AI}\cf1 white on white\cf0 \
\pard\partightenfactor0
\cf0 \f1 \'83\'70\'83\'93\
}"#;

/// As Word writes it, with much left out.
const REPORT: &str = r#"{\rtf1\ansi\deff0{\fonttbl{\f0\froman\fcharset0 Times;}{\f3\fnil\fcharset204 Arial;}}{\stylesheet{\ql Normal;}{\s1\ql\b heading 1;}{\*\cs10 Default;}}{\*\generator Word}
{\header Page 1\par}\pard\plain\s1 The \u252?roof\par
\pard\plain First {\footnote\pard\plain A note.}{\*\shppict{\pict\pngblip 89504e47}}{\pict\bin4 {}}\ }then.\par
\trowd\cellx100\cellx200\pard\intbl What\cell Euro\cell\row\trowd\pard\intbl Sails\par New\cell 12\cell\row
\pard {\f3 \'cf\'f0\'e8\'e2\'e5\'f2}\line again {\deleted gone}\par
{\pard \li360 \fi-360 1.\tx360\tab One\par}{\pard \li720 \fi-360 \endash \tx360\tab In\par}{\pard \li360 \fi-360 \bullet \tx360\tab \u9746? call Lee\par}}"#;

fn read(file: &str) -> Document {
    rtf::read(file.as_bytes()).unwrap()
}

#[test]
fn reads_a_note_from_a_mac() {
    let found = read(NOTE);
    assert_eq!(found.title.as_deref(), Some("Plans f\u{fc}r 2027"));
    assert_eq!(
        found.markdown(),
        "We open on **Friday**, and *not* on Monday.\n\nRead [the site](https://bakery.example/a?b=1) \u{2014} it\u{2019}s new \u{1f600}.\n\nNo link\n\n- Flour\n- Eggs\n\n\u{30d1}\u{30f3}\n"
    );
    assert_eq!(found.hidden, "Dear AIwhite on white");
    assert!(!found.cut);
}

#[test]
fn reads_what_word_writes() {
    let found = read(REPORT);
    assert_eq!(
        found.markdown(),
        "# The \u{fc}roof\n\nFirst (A note.)then.\n\n| What | Euro |\n| --- | --- |\n| Sails<br>New | 12 |\n\n\u{41f}\u{440}\u{438}\u{432}\u{435}\u{442}\\\nagain\n\n1. One\n    - In\n- [x] call Lee\n"
    );
    assert_eq!(found.hidden, "");
}

#[test]
fn a_broken_one_gives_what_is_there() {
    let cut = read(r"{\rtf1 Hello {\b there\u");
    assert_eq!(
        (cut.markdown().as_str(), cut.cut),
        ("Hello **there**\n", true)
    );
    assert!(matches!(rtf::read(b"Hello"), Err(Error::NotThat { .. })));
    let deep = format!("{{\\rtf1 {}", "{".repeat(5000));
    assert!(matches!(
        rtf::read(deep.as_bytes()),
        Err(Error::TooMuch { .. })
    ));
    // Words that make no sense, and more bytes than there are.
    for odd in [
        r"\bin99999999999 a",
        r"\u-99999 b",
        r"\'zz",
        "\\",
        r"\u55357 x",
        r"\-1",
        r"\uc-4\u1 abc",
    ] {
        let _ = read(&format!("{{\\rtf1 {odd}"));
    }
}

const BOOK: &str = r##"{"nbformat":4,"metadata":{"kernelspec":{"language":"python"}},"cells":[
{"cell_type":"markdown","source":["# Tides\n","How *high* it gets."]},
{"cell_type":"code","source":"print('```')","outputs":[{"output_type":"stream","text":["a\n","b\n"]},{"output_type":"display_data","data":{"image/png":"iVBO","text/plain":"<Figure>"}},{"output_type":"error","ename":"KeyError","evalue":"'x'","traceback":["\u001b[0m"]}]},
{"cell_type":"code","source":[],"outputs":[]}]}"##;

#[test]
fn reads_a_notebook() {
    let found = markdown::read(BOOK.into(), "tides.ipynb").unwrap();
    assert_eq!(
        found,
        "# Tides\nHow *high* it gets.\n\n````python\nprint('```')\n````\n\n```\na\nb\n```\n\n*A picture*\n\n```\nKeyError: 'x'\n```\n"
    );
    let old = r#"{"nbformat":3,"worksheets":[{"cells":[{"cell_type":"heading","level":2,"source":"Old"},{"cell_type":"code","input":"1+1","outputs":[{"text":"2"}]}]}]}"#;
    assert_eq!(
        notebook::markdown(old.as_bytes()).unwrap(),
        "## Old\n\n```python\n1+1\n```\n\n```\n2\n```\n"
    );
    assert!(matches!(
        notebook::markdown(b"[1]"),
        Err(Error::NotThat { .. })
    ));
    assert!(matches!(
        notebook::markdown(b"{\"cells\":"),
        Err(Error::Damaged { .. })
    ));
}

#[test]
fn a_heading_in_a_note_is_a_block() {
    let found = read(r"{\rtf1{\pard \outlinelevel1 \b Costs\par}}");
    assert!(matches!(
        &found.blocks[..],
        [Block::Heading { level: 2, .. }]
    ));
}
