use crate::html::{Clean, clean, decode};
use crate::{Error, Limit};

/// A page with something of everything.
pub const WHOLE: &str = "<!DOCTYPE html><html><head><title>News</title><style>\
.pre{display:none} td.big > b{font-size:20px} @media (max-width:400px){.wide{display:none}}</style></head>\
<body bgcolor='#fafafa' style=\"font:14px/1.5 'Open Sans',Arial\"><div class=pre>Look inside</div>\
<table width=600 background=http://e.example/back.png><tr><td class='big wide' style='color:#333;padding:0 4px'>\
<b>Hello</b> <a href='https://e.example/?a=1&amp;b=2'>shop</a><img src=https://e.example/a.png width=20 alt=shop>\
</td></tr></table><ul><li>one<li>two</ul><blockquote>quoted</blockquote><pre>a  b</pre>\
<svg><circle r=1 /></svg><p style='color:#fafafa'>nobody sees this</p><script>let a = '</b>'</script></body></html>";

fn page(html: &str) -> Clean {
    clean(html, 600).unwrap()
}

/// Everything a page may be made of. If this has to change, so has the promise
/// in `docs/FORMATS.md`.
pub fn is_safe(html: &str) {
    let low = html.to_ascii_lowercase();
    let mut rest = low.as_str();
    while let Some((_, after)) = rest.split_once('<') {
        // A `>` in text is escaped, and a quoted value cannot hold one either.
        let (tag, more) = after.split_once('>').expect("a tag that never ends");
        rest = more;
        let tag = tag.trim_start_matches('/');
        let (name, attributes) = tag.split_once(' ').unwrap_or((tag, ""));
        let tags = [
            "a",
            "abbr",
            "address",
            "b",
            "bdi",
            "big",
            "blockquote",
            "br",
            "caption",
            "center",
            "cite",
            "code",
            "col",
            "colgroup",
            "dd",
            "del",
            "dfn",
            "div",
            "dl",
            "dt",
            "em",
            "font",
            "h1",
            "h2",
            "h3",
            "h4",
            "h5",
            "h6",
            "hr",
            "i",
            "img",
            "ins",
            "kbd",
            "li",
            "mark",
            "ol",
            "p",
            "pre",
            "q",
            "rp",
            "rt",
            "ruby",
            "s",
            "samp",
            "small",
            "span",
            "strike",
            "strong",
            "sub",
            "sup",
            "table",
            "tbody",
            "td",
            "tfoot",
            "th",
            "thead",
            "time",
            "tr",
            "tt",
            "u",
            "ul",
            "var",
            "wbr",
        ];
        assert!(tags.contains(&name), "<{name}> in {html}");
        let mut left = attributes;
        while !left.trim().is_empty() {
            let (name, after) = left.trim().split_once("=\"").expect(attributes);
            let (value, after) = after.split_once('"').expect(attributes);
            left = after;
            let names = [
                "align",
                "alt",
                "bgcolor",
                "border",
                "cellpadding",
                "cellspacing",
                "color",
                "colspan",
                "data-cid",
                "data-link",
                "data-outside",
                "data-outside-background",
                "dir",
                "height",
                "href",
                "lang",
                "nowrap",
                "rel",
                "rowspan",
                "size",
                "src",
                "start",
                "style",
                "target",
                "type",
                "valign",
                "value",
                "width",
            ];
            assert!(names.contains(&name), "{name} in {html}");
            match name {
                "src" => assert!(value.starts_with("data:image/"), "{value}"),
                "href" => {
                    let known = ["http:", "https:", "mailto:", "tel:"];
                    assert!(known.iter().any(|k| value.starts_with(k)), "{value}");
                }
                "style" => {
                    for bad in [
                        "url",
                        "@",
                        "\\",
                        "expression",
                        "image",
                        "position",
                        "var(",
                        "/*",
                    ] {
                        assert!(!value.contains(bad), "{bad} in {value}");
                    }
                }
                _ => {}
            }
        }
    }
}

#[test]
fn keeps_an_ordinary_page() {
    let made = page(
        "<html><body bgcolor=#ffffff><h1>Hello</h1><p style='color:red'>Tea &amp; <b>cake</b></p>\
         <ul><li>one<li><p>two</p></ul><table width=100%><tr><td colspan=2>a</td><td>b</td></tr></table>",
    );
    is_safe(&made.html);
    assert_eq!(
        made.html,
        "<div bgcolor=\"#ffffff\"><h1>Hello</h1><p style=\"color:red\">Tea &amp; <b>cake</b></p>\
         <ul><li>one</li><li><p>two</p></li></ul><table width=\"100%\"><tbody><tr>\
         <td colspan=\"2\">a</td><td>b</td></tr></tbody></table></div>"
    );
    assert_eq!(made.text, "Hello\n\nTea & cake\n\n- one\n- two\n\na b");
    assert_eq!(made.hidden, "");
}

#[test]
fn nothing_can_run_or_load() {
    for bad in [
        "<script>alert(1)</script>",
        "<img src=x onerror=alert(1)>",
        "<svg onload=alert(1)><script>alert(1)</script></svg>",
        "<svg><foreignObject><img src=http://e.example/1></foreignObject></svg>",
        "<math><mtext></table><img src=http://e.example/ onerror=alert(1)></math>",
        "<a href=javascript:alert(1)>x</a>",
        "<a href='java\nscript:alert(1)'>x</a>",
        "<a href=' &#1; javascript:alert(1)'>x</a>",
        "<a href='data:text/html,<script>alert(1)</script>'>x</a>",
        "<a href='/relative'>x</a>",
        "<iframe src=http://e.example></iframe>",
        "<object data=http://e.example><embed src=http://e.example></object>",
        "<form action=http://e.example><input name=q autofocus onfocus=alert(1)><button formaction=http://e.example>Go</button></form>",
        "<base href=http://e.example/><meta http-equiv=refresh content='0;url=http://e.example'>",
        "<link rel=stylesheet href=http://e.example/a.css><link rel=dns-prefetch href=//e.example>",
        "<style>@import url(http://e.example/a.css); p{background:url(http://e.example/b)}</style><p>x",
        "<style>@font-face{font-family:x;src:url(http://e.example/f)}</style><p style='font-family:x'>x",
        "<p style='background:url(http://e.example/a)'>x",
        "<p style='background-image:image-set(\"http://e.example/a\" 1x)'>x",
        "<p style='list-style:url(http://e.example/a);cursor:url(http://e.example/a),auto'>x",
        "<p style='background:\\75\\72\\6c(http://e.example/a)'>x",
        "<p style='width:expression(alert(1));behavior:url(#x)'>x",
        "<p style='content:url(http://e.example/a);border-image:url(http://e.example/a) 1'>x",
        "<p style='color:red;\"><script>alert(1)</script>'>x",
        "<p style=\"font-family:'a&quot;onclick=alert(1) '\">x",
        "<img srcset='http://e.example/a 1x' src=''>",
        "<picture><source srcset=http://e.example/a><img alt=x></picture>",
        "<video poster=http://e.example/a src=http://e.example/b autoplay></video>",
        "<table background=http://e.example/a><tr><td>x</table>",
        "<img src='data:image/svg+xml;base64,PHN2Zz4='>",
        "<img src='file:///etc/passwd'><img src='\\\\e.example\\a'>",
        "<noscript><p title='</noscript><img src=x onerror=alert(1)>'></noscript>",
        "<title></title><textarea></textarea><xmp><img src=x onerror=alert(1)></xmp>",
        "<!--><img src=x onerror=alert(1)>--><!--[if mso]><img src=http://e.example/a><![endif]-->",
        "<template><img src=http://e.example/a></template>",
        "<div style='position:fixed;top:0;left:0;z-index:9'>over everything</div>",
        "<p id=location name=cookie class=x>x",
    ] {
        let made = page(bad);
        is_safe(&made.html);
        // Browsers read it the way we meant it: cleaning it again changes nothing
        // but the numbers of the marks.
        assert!(!made.html.contains("e.example"), "{bad} gave {}", made.html);
        assert!(
            !made.html.contains("<img src=\"x"),
            "{bad} gave {}",
            made.html
        );
    }
}

#[test]
fn outside_pictures_are_listed_and_marked() {
    let made = page(
        "<p>a</p><img src=https://e.example/a.png width=200 height=100 alt='Our \"shop\"'>\
         <img src=//e.example/dot.gif width=1 height=1>\
         <img src='http://e.example/b?x=1&amp;y=2' style='width:50px;display:none'>\
         <div style='background:#eee url(\"https://e.example/back.png\") no-repeat'>b</div>\
         <img src=cid:pic@1><img src='data:image/png;base64,iVBORw0KGgo='>",
    );
    is_safe(&made.html);
    let all: Vec<_> = made
        .outside
        .iter()
        .map(|o| {
            (
                o.address.as_str(),
                o.width,
                o.height,
                o.hidden,
                o.background,
            )
        })
        .collect();
    assert_eq!(
        all,
        [
            (
                "https://e.example/a.png",
                Some(200),
                Some(100),
                false,
                false
            ),
            ("https://e.example/dot.gif", Some(1), Some(1), true, false),
            ("http://e.example/b?x=1&y=2", Some(50), None, true, false),
            ("https://e.example/back.png", None, None, false, true),
        ]
    );
    assert_eq!(made.outside[0].alt, "Our \"shop\"");
    assert!(
        made.html
            .contains("<img data-outside=\"0\" alt=\"Our &quot;shop&quot;\"")
    );
    assert!(
        made.html
            .contains("<div data-outside-background=\"3\" style=\"background-color:#eee\">")
    );
    assert!(made.html.contains("<img data-cid=\"pic@1\">"));
    assert!(
        made.html
            .contains("<img src=\"data:image/png;base64,iVBORw0KGgo=\">")
    );
}

#[test]
fn a_mark_in_the_text_is_not_a_mark() {
    let made =
        page("<p>data-outside=\"0\"</p><img src=https://e.example/a alt='data-outside=\"0\"'>");
    assert_eq!(made.html.matches("data-outside=\"0\"").count(), 1);
}

#[test]
fn links_say_where_they_lead() {
    let made = page(
        "<a href=https://e.example/login>https://bank.example/ <b>login</b></a>\
         <a href='mailto:dana@example.org'>Dana<span style='display:none'> or not</span></a>\
         <a name=top>nothing</a>",
    );
    let all: Vec<_> = made
        .links
        .iter()
        .map(|l| (l.address.as_str(), l.text.as_str()))
        .collect();
    assert_eq!(
        all,
        [
            ("https://e.example/login", "https://bank.example/ login"),
            ("mailto:dana@example.org", "Dana"),
        ]
    );
    let start = "<a href=\"https://e.example/login\" target=\"_blank\" rel=\"noopener noreferrer nofollow\" data-link=\"0\">";
    assert!(made.html.contains(start), "{}", made.html);
}

#[test]
fn text_that_people_cannot_see_comes_apart() {
    for hide in [
        "<p style='display:none'>SECRET</p>",
        "<p hidden>SECRET</p>",
        "<p style='visibility:hidden'>SECRET</p>",
        "<p style='opacity:0'>SECRET</p>",
        "<div style='opacity:.2'><p style='opacity:.2'>SECRET</p></div>",
        "<p style='font-size:0'>SECRET</p>",
        "<p style='font-size:1px'>SECRET</p>",
        "<p style='font:0/0 a'>SECRET</p>",
        "<div style='font-size:2px'><p style='font-size:1em'>SECRET</p></div>",
        "<p style='color:#fff'>SECRET</p>",
        "<p style='color:#fefefe'>SECRET</p>",
        "<font color=white>SECRET</font>",
        "<p style='color:transparent'>SECRET</p>",
        "<p style='color:rgba(0,0,0,.02)'>SECRET</p>",
        "<p style='color:hsl(0,0%,100%)'>SECRET</p>",
        "<table bgcolor=black><tr><td style='color:#000'>SECRET</td></tr></table>",
        "<div style='background:navy'><span style='color:#000080'>SECRET</span></div>",
        "<div style='max-height:0;overflow:hidden'>SECRET</div>",
        "<div style='width:1px;height:1px;overflow:hidden'>SECRET</div>",
        "<style>.x{display:none}</style><p class=x>SECRET</p>",
        "<style>div .x{color:#fff !important}</style><div><p class='y x' style='color:red'>SECRET</p></div>",
        "<style>#a > p{font-size:0}</style><div id=a><p>SECRET</p></div>",
        "<style>@media screen and (min-width:300px){.x{display:none}}</style><p class=x>SECRET</p>",
        "<style>/* { */ .y{} .x{display:none}</style><p class=x>SECRET</p>",
        "<p>\u{e0053}\u{e0045}\u{e0043}\u{e0052}\u{e0045}\u{e0054}</p>",
    ] {
        let made = page(&format!("<p>Seen.</p>{hide}<p>Also seen.</p>"));
        is_safe(&made.html);
        assert!(!made.text.contains("SECRET"), "{hide} gave {:?}", made.text);
        assert_eq!(made.hidden, "SECRET", "{hide}");
        assert!(
            made.text.starts_with("Seen.") && made.text.ends_with("Also seen."),
            "{hide}"
        );
    }
}

#[test]
fn text_that_people_can_see_stays() {
    for show in [
        "<p style='color:#888'>SHOWN</p>",
        "<div style='background:#000'><p style='color:#fff'>SHOWN</p></div>",
        "<div bgcolor=#000000 style='color:white'>SHOWN</div>",
        "<div style='visibility:hidden'><p style='visibility:visible'>SHOWN</p></div>",
        "<div style='height:0'>SHOWN</div>",
        "<p style='font-size:11px'>SHOWN</p>",
        "<div style='font-size:0'><p style='font-size:14px'>SHOWN</p></div>",
        "<style>@media print{.x{display:none}} @media (max-width:300px){.x{display:none}}</style><p class=x>SHOWN</p>",
        "<style>.x{display:none} .x{display:block}</style><p class=x>SHOWN</p>",
        "<style>.x:hover{display:none} .y .x{display:none}</style><p class=x>SHOWN</p>",
        // These would hide it, so they are taken out of the page, and it shows.
        "<p style='position:absolute;left:-9999px'>SHOWN</p>",
        "<p style='text-indent:-9999px'>SHOWN</p>",
        "<p style='margin-left:-9999px'>SHOWN</p>",
        "<p style='clip:rect(0,0,0,0);transform:scale(0)'>SHOWN</p>",
        "<p style='line-height:0'>SHOWN</p>",
        "<details><summary></summary>SHOWN</details>",
    ] {
        let made = page(show);
        is_safe(&made.html);
        assert_eq!(
            (made.text.as_str(), made.hidden.as_str()),
            ("SHOWN", ""),
            "{show}"
        );
        assert!(!made.html.contains(":-"), "{show} gave {}", made.html);
    }
}

#[test]
fn a_page_may_look_different_on_a_phone() {
    let html = "<style>.phone{display:none} @media only screen and (max-width:480px){.desk{display:none!important}.phone{display:block!important}}</style>\
                <p class=desk>Desk</p><p class=phone>Phone</p>";
    assert_eq!(clean(html, 600).unwrap().text, "Desk");
    assert_eq!(clean(html, 390).unwrap().text, "Phone");
}

#[test]
fn reads_as_it_looks() {
    let made = page(
        "<p>one\n two<br>three</p><blockquote>quoted<br>twice</blockquote><ol start=3><li>c<ul><li>d</ul><li>e</ol>\
         <pre>a  b\n  c</pre><p>\u{200c}&nbsp;\u{200c}&nbsp;</p><p>soft\u{ad}ly</p>",
    );
    assert_eq!(
        made.text,
        "one two\nthree\n\n> quoted\n> twice\n\n3. c\n  - d\n4. e\n\na  b\n  c\n\nsoftly"
    );
}

#[test]
fn a_page_made_to_be_heavy_is_no_trouble() {
    let deep = page(&format!("{}SHOWN", "<div>".repeat(1_000)));
    assert_eq!(deep.text, "SHOWN");
    assert!(deep.html.len() < 5_000, "deeper than anybody needs");
    let rules = ".a .b .c .d{color:red}".repeat(4_000);
    let many = "<div class='a b c d'>".repeat(100) + &"<p class=d>x</p>".repeat(500);
    is_safe(&page(&format!("<style>{rules}</style>{many}")).html);
}

/// Far too much for the parser. It has to notice, and the mail around such a
/// page can still be read.
#[test]
fn endless_work_is_given_up() {
    let html = "<div>".repeat(100_000);
    let mail = format!("Subject: Hi\r\nContent-Type: text/html\r\n\r\n{html}");
    let mail = crate::mail::read(mail.as_bytes()).unwrap();
    assert_eq!((mail.subject.as_str(), mail.text.as_str()), ("Hi", ""));
    let too_much = Err(Error::too_much(Limit::Time));
    assert_eq!(clean(&html, 600), too_much);
    // Either answer is fine for these, as long as there is one.
    for odd in ["<table><tr><td>", "<a><b><i><font>", "<p><button>"] {
        let got = clean(&odd.repeat(20_000), 600);
        assert!(got.is_ok() || got == too_much);
    }
}

/// What we say about a page has to be true of the page we give, also when
/// something in between was left out.
#[test]
fn what_is_said_is_true_of_what_is_shown() {
    for (html, text, hidden) in [
        // Not an element we know, but it hides something.
        (
            "<odd style='display:none'>SECRET</odd>SHOWN",
            "SHOWN",
            "SECRET",
        ),
        ("<style>html{display:none}</style>SECRET", "", "SECRET"),
        (
            "<style>html{background:#000}</style><p style='color:#fff'>SHOWN",
            "SHOWN",
            "",
        ),
        // Without the button, the paragraph ends before the block, and the
        // block can be seen.
        (
            "<p style='display:none'><button><div>SHOWN</div></button></p>",
            "SHOWN",
            "",
        ),
        (
            "<h1 style='font-size:0'><odd><h2 style='font-size:20px'>SHOWN</h2></odd></h1>",
            "SHOWN",
            "",
        ),
        ("<pre>\n\n a</pre>", "a", ""),
        // In a frame, the table ends the paragraph.
        (
            "<p hidden>SECRET<table><tr><td>SHOWN</table>",
            "SHOWN",
            "SECRET",
        ),
    ] {
        let made = page(html);
        is_safe(&made.html);
        assert_eq!(
            (made.text.trim(), made.hidden.as_str()),
            (text, hidden),
            "{html} gave {}",
            made.html
        );
        let again = page(&made.html);
        assert_eq!(
            (again.text, again.hidden),
            (made.text, made.hidden),
            "{html}"
        );
    }
}

#[test]
fn marks_that_a_page_brings_itself_are_not_ours() {
    let made = page(
        "<img data-outside=7 data-cid=x><a href=https://e.example data-link=9>a</a><p data-outside-background=3>b",
    );
    assert!(made.outside.is_empty());
    assert_eq!(made.html.matches("data-").count(), 1, "{}", made.html);
    assert!(made.html.contains("data-link=\"0\""));
}

#[test]
fn a_large_ordinary_page_is_not_too_much() {
    let part = "<div><h2>Part</h2><p>Some <b>words</b> and <a href=https://e.example>a link</a>.\
                <table><tr><td><font size=2>one<td>two<tr><td>three<td>four</table><ul><li>a<li>b</ul></div>";
    let html = format!("<html><body>{}", part.repeat(10_000));
    let made = page(&html);
    assert_eq!((html.len() / 1_000_000, made.links.len()), (1, 10_000));
}

#[test]
fn finds_the_encoding_of_a_page() {
    assert_eq!(
        decode(b"<meta charset=windows-1252><p>caf\xe9"),
        "<meta charset=windows-1252><p>café"
    );
    assert_eq!(
        decode("<meta charset=latin1><p>café".as_bytes()),
        "<meta charset=latin1><p>café"
    );
    let old = b"<meta http-equiv=Content-Type content=\"text/html; charset=koi8-r\">\xf4\xc1\xca";
    assert!(decode(old).ends_with("Чай") || decode(old).ends_with("Тай"));
}
