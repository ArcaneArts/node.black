//! One change, and the whole file after it.

use nbk_settings::{File, Format, New, Refused, apply};

fn text(text: &str) -> New {
    New::Text(text.into())
}
fn written(text: &str) -> New {
    New::Written(text.into())
}
fn typed(text: &str) -> New {
    New::Typed(text.into())
}

fn read(format: Format, before: &str) -> File<'_> {
    File::read(before, format).unwrap_or_else(|e| panic!("{e}\n{before}"))
}

fn set(format: Format, before: &str, path: &str, new: &New) -> Result<String, Refused> {
    let file = read(format, before);
    Ok(apply(before, &file.set(file.find(path)?, new)?))
}
fn add(format: Format, before: &str, path: &str, new: &New) -> Result<String, Refused> {
    let file = read(format, before);
    Ok(apply(before, &file.add(file.find(path)?, new)?))
}
fn take(format: Format, before: &str, path: &str) -> Result<String, Refused> {
    let file = read(format, before);
    Ok(apply(before, &file.take(file.find(path)?)?))
}

#[track_caller]
fn becomes(found: Result<String, Refused>, after: &str) {
    match found {
        Ok(found) => assert_eq!(found, after),
        Err(e) => panic!("refused: {e}\nwanted: {after}"),
    }
}

use Format::{Ini, Json, Json5, Properties, Toml, Xml, Yaml};

#[test]
fn json_keeps_everything_else() {
    let before =
        "// top\n{ \"a\" : 1.0, /* b */\t\"b\": \"x\", \"c\": [1,2 , 3],\n  \"a/b~\": null,}";
    becomes(
        set(Json, before, "/a", &written("2.50")),
        &before.replace("1.0", "2.50"),
    );
    becomes(
        set(Json, before, "/b", &text("say \"hi\"\n\\é")),
        &before.replace("\"x\"", r#""say \"hi\"\n\\é""#),
    );
    becomes(
        set(Json, before, "/c/1", &written("-2e9")),
        &before.replace("2 ,", "-2e9 ,"),
    );
    becomes(
        set(Json, before, "/a~1b~0", &New::Bool(true)),
        &before.replace("null", "true"),
    );
    becomes(
        set(Json, before, "/a~1b~0", &typed("30")),
        &before.replace("null", "30"),
    );
    becomes(
        set(Json, before, "/a~1b~0", &typed("30 s")),
        &before.replace("null", "\"30 s\""),
    );
    becomes(
        set(Json, before, "/a", &New::Nothing),
        &before.replace("1.0", "null"),
    );
}

#[test]
fn a_change_is_only_the_letters_that_differ() {
    let before = "{\"port\": 8080, \"host\": \"example.org\"}";
    let file = read(Json, before);
    let puts = file
        .set(file.find("/port").unwrap(), &written("8081"))
        .unwrap();
    assert_eq!(puts.len(), 1);
    assert_eq!(
        (&before[puts[0].place.clone()], puts[0].text.as_str()),
        ("0", "1")
    );
    let puts = file
        .set(file.find("/host").unwrap(), &text("example.org"))
        .unwrap();
    assert!(puts.is_empty());
}

#[test]
fn a_number_has_to_stay_one() {
    for wrong in ["", "abc", "01", "1 2", "1, 2", "0x1F", "1 // no", "}"] {
        let refused = set(Json, "[1]", "/0", &written(wrong));
        assert!(
            matches!(refused, Err(Refused::NotThat(_))),
            "{wrong}: {refused:?}"
        );
    }
    becomes(set(Json5, "[1]", "/0", &written("0x1F")), "[0x1F]");
    becomes(set(Yaml, "a: 0x1F\n", "/a", &written("0x20")), "a: 0x20\n");
    becomes(
        set(Yaml, "a: 1_000\n", "/a", &written("2_000")),
        "a: 2_000\n",
    );
    becomes(
        set(Toml, "a = 1_000 # x\n", "/a", &written("0b11")),
        "a = 0b11 # x\n",
    );
    assert!(set(Yaml, "a: 1\n", "/a", &typed("nginx:1.21")).is_err());
    becomes(
        set(Yaml, "a: x\n", "/a", &typed("nginx:1.21")),
        "a: nginx:1.21\n",
    );
    becomes(set(Yaml, "a: x\n", "/a", &typed("1.20")), "a: 1.20\n");
    assert!(set(Toml, "a = 1\n", "/a", &written("007")).is_err());
    assert!(set(Toml, "a = 1\n", "/a", &written("1\nb = 2")).is_err());
    assert!(set(Yaml, "a: 1\n", "/a", &written("1\nb: 2")).is_err());
    assert!(set(Yaml, "a: 1\n", "/a", &written("2026-12-24")).is_err());
}

#[test]
fn json5_keeps_its_quotes() {
    let before = "{a: 'x', $b: +.5, c: [0x1F, NaN], 'd': \"y\"}";
    becomes(
        set(Json5, before, "/a", &text("it's \"x\"")),
        &before.replace("'x'", r#"'it\'s "x"'"#),
    );
    becomes(
        set(Json5, before, "/d", &text("it's")),
        &before.replace("\"y\"", "\"it's\""),
    );
    becomes(
        set(Json5, before, "/$b", &written(".25")),
        &before.replace("+.5", ".25"),
    );
}

#[test]
fn words_in_yaml_keep_their_meaning() {
    let quoted = [
        "no",
        "No",
        "NO",
        "on",
        "off",
        "yes",
        "y",
        "N",
        "true",
        "null",
        "~",
        "",
        "1.20",
        "1",
        "0x1F",
        "0o7",
        "1_000",
        ".inf",
        "1e3",
        "2026-12-24",
        "2026-12-24 10:00:00",
        "22:22",
        "a: b",
        "a #b",
        "- a",
        "-",
        "? a",
        "#a",
        "&a",
        "*a",
        "!a",
        "|",
        ">",
        "%a",
        "@a",
        "`a",
        "'a",
        "\"a",
        "{a",
        "[a",
        "]",
        ",a",
        " a",
        "a ",
        "a:",
        "=",
        "<<",
        "---",
        "a\nb",
        "a\tb",
        "\u{7}",
        "\u{85}",
        "\u{feff}a",
        ":a:",
    ];
    for one in quoted {
        for before in [
            "a: old # note\nb: 1\n",
            "a: [old, x]\n",
            "a: \"old\"\n",
            "a: 'old'\n",
            "a:\n",
            "a: ~\n",
        ] {
            let path = if before.contains('[') { "/a/0" } else { "/a" };
            let after =
                set(Yaml, before, path, &text(one)).unwrap_or_else(|e| panic!("{one:?}: {e}"));
            assert!(
                after.contains('"') || after.contains('\''),
                "{one:?} has no quotes: {after}"
            );
            let file = read(Yaml, &after);
            assert_eq!(file.values()[file.find(path).unwrap()].text, one, "{after}");
        }
    }
    let plain = [
        "1.2.3",
        "8080:80",
        "http://example.org/#x",
        "node:18-alpine",
        "it's",
        "/usr/bin",
        "-Xmx2g",
        "--flag",
        "a,b",
        "é",
        "yes please",
        "a \"b\"",
    ];
    for one in plain {
        becomes(
            set(Yaml, "a: old # note\n", "/a", &text(one)),
            &format!("a: {one} # note\n"),
        );
    }
    // In brackets a comma is the end.
    becomes(
        set(Yaml, "a: [old, x]\n", "/a/0", &text("a,b")),
        "a: [\"a,b\", x]\n",
    );
}

#[test]
fn yes_and_no_stay_in_the_words_of_the_file() {
    becomes(set(Yaml, "a: yes\n", "/a", &New::Bool(false)), "a: no\n");
    becomes(set(Yaml, "a: Off\n", "/a", &New::Bool(true)), "a: On\n");
    becomes(
        set(Yaml, "a: TRUE\n", "/a", &New::Bool(false)),
        "a: FALSE\n",
    );
    becomes(set(Yaml, "a: 3\n", "/a", &New::Bool(false)), "a: false\n");
    becomes(
        set(
            Ini,
            "[php]\nerrors = Off ; x\n",
            "/php/errors",
            &New::Bool(true),
        ),
        "[php]\nerrors = On ; x\n",
    );
    becomes(
        set(Properties, "a=true\n", "/a", &New::Bool(false)),
        "a=false\n",
    );
    becomes(
        set(Xml, "<a b=\"true\"/>", "/a/@b", &New::Bool(false)),
        "<a b=\"false\"/>",
    );
}

#[test]
fn a_missing_value_in_yaml_gets_one() {
    becomes(set(Yaml, "a:\nb: 1\n", "/a", &text("x")), "a: x\nb: 1\n");
    becomes(
        set(Yaml, "a: # note\nb: 1\n", "/a", &typed("5")),
        "a: 5 # note\nb: 1\n",
    );
    becomes(set(Yaml, "a: ", "/a", &text("x")), "a: x");
    becomes(set(Yaml, "a:", "/a", &text("no")), "a: \"no\"");
    becomes(set(Yaml, "{a: , b: 1}", "/a", &text("x")), "{a: x, b: 1}");
}

#[test]
fn anchors_tags_and_merges_stay() {
    let before = "base: &base\n  a: 1\n  b: &name x\nweb:\n  <<: *base\n  c: *name\n  d: !secret pass\n  e: !!str 5\n  f: 2\n";
    becomes(
        set(Yaml, before, "/base/b", &text("z")),
        &before.replace("&name x", "&name z"),
    );
    becomes(
        set(Yaml, before, "/web/f", &written("3")),
        &before.replace("f: 2", "f: 3"),
    );
    for path in ["/web/<<", "/web/c", "/web/d", "/web/e"] {
        assert!(
            matches!(set(Yaml, before, path, &text("x")), Err(Refused::Locked(_))),
            "{path}"
        );
    }
    let file = read(Yaml, before);
    let shared = |path: &str| file.values()[file.find(path).unwrap()].shared;
    assert!(shared("/base/a") && shared("/base/b") && !shared("/web/f"));
}

#[test]
fn blocks_of_text_in_yaml() {
    let before = "a:\n  run: |  # why\n    one\n      two\n\n    three\n\n  next: 1\n";
    becomes(
        set(Yaml, before, "/a/run", &text("one\n  2\n\nthree\n")),
        &before.replace("two", "2"),
    );
    becomes(
        set(Yaml, before, "/a/run", &text("x")),
        "a:\n  run: |-  # why\n    x\n\n  next: 1\n",
    );
    becomes(
        set(Yaml, before, "/a/run", &text("  x\ny\n")),
        "a:\n  run: |2  # why\n      x\n    y\n\n  next: 1\n",
    );
    becomes(
        set(Yaml, before, "/a/run", &text("")),
        "a:\n  run: \"\"\n\n  next: 1\n",
    );
    becomes(
        set(Yaml, "a: |-\n  x\n  y", "/a", &text("x\nz")),
        "a: |-\n  x\n  z",
    );
    becomes(
        set(Yaml, "a: |+\n  x\n\n\nb: 1\n", "/a", &text("y\n\n\n")),
        "a: |+\n  y\n\n\nb: 1\n",
    );
    becomes(
        set(Yaml, "- |\n x\n- b\n", "/0", &text("y\n")),
        "- |\n y\n- b\n",
    );
    let folded = "a: >\n  some words\n  go on\n\n  next\n  one\n\n  last\nb: 1\n";
    becomes(
        set(Yaml, folded, "/a", &text("some words go on\nother\nlast\n")),
        "a: >\n  some words\n  go on\n\n  other\n\n  last\nb: 1\n",
    );
}

#[test]
fn lists_in_yaml() {
    let before = "a:\n  - x # one\n  -   \"y\" # two\n\n# end\nb: 1\n";
    becomes(
        add(Yaml, before, "/a", &text("no")),
        "a:\n  - x # one\n  -   \"y\" # two\n  -   \"no\"\n\n# end\nb: 1\n",
    );
    becomes(
        take(Yaml, before, "/a/0"),
        "a:\n  -   \"y\" # two\n\n# end\nb: 1\n",
    );
    becomes(
        take(Yaml, before, "/a/1"),
        "a:\n  - x # one\n\n# end\nb: 1\n",
    );
    becomes(
        take(Yaml, "a: # why\n- x\nb: 1\n", "/a/0"),
        "a: [] # why\nb: 1\n",
    );
    becomes(add(Yaml, "a: []\n", "/a", &typed("80")), "a: [80]\n");
    becomes(add(Yaml, "- 1\n- 2", "", &written("3")), "- 1\n- 2\n- 3");
    becomes(take(Yaml, "- 1\n- 2", "/1"), "- 1");
    becomes(take(Yaml, "- 1\n", "/0"), "[]\n");
    becomes(
        add(Yaml, "- - a\n  - b\n- c: 1\n", "/0", &text("x")),
        "- - a\n  - b\n  - x\n- c: 1\n",
    );
    becomes(
        take(Yaml, "- - a\n  - b\n- c: 1\n", "/0/0"),
        "- - b\n- c: 1\n",
    );
    becomes(
        add(Yaml, "a: [x, 'y']\n", "/a", &text("z")),
        "a: [x, 'y', 'z']\n",
    );
    becomes(take(Yaml, "a: [x, 'y', z]\n", "/a/1"), "a: [x, z]\n");
    assert_eq!(
        add(Yaml, "a:\n  - b: 1\n", "/a", &text("x")),
        Err(Refused::NotSimple)
    );
    assert_eq!(
        take(Yaml, "a:\n  - b: 1\n", "/a/0"),
        Err(Refused::NotSimple)
    );
    // An item that others repeat cannot go.
    assert!(take(Yaml, "a:\n  - &x 1\n  - 2\nb: *x\n", "/a/0").is_err());
}

#[test]
fn brackets_that_close_right_below_a_name() {
    let before = "on:\n  b: [\n    \"x\", # it's one\n    # \"no\"\n    'y # z'\n  ]\n  c: {\n  \"d\": 1,\n  é: \"it's\"\n}\n  e: 2\n";
    becomes(
        set(Yaml, before, "/on/b/1", &text("w")),
        &before.replace("y # z", "w"),
    );
    becomes(
        set(Yaml, before, "/on/c/é", &text("ü")),
        &before.replace("it's\"\n}", "ü\"\n}"),
    );
    becomes(
        set(Yaml, before, "/on/e", &written("3")),
        &before.replace("e: 2", "e: 3"),
    );
    becomes(
        add(Yaml, before, "/on/b", &text("z")),
        &before.replace("'y # z'", "'y # z',\n    'z'"),
    );
    // What is really wrong still is, at the same place.
    assert_eq!(
        File::read("a: [\n  \"x\"\n]\nb: [1\nc: 2\n", Yaml)
            .unwrap_err()
            .line,
        5
    );
}

#[test]
fn several_documents_in_one_file() {
    let before = "---\na: 1\n---\n# two\na: 2\n...\n";
    becomes(
        set(Yaml, before, "/1/a", &written("3")),
        &before.replace("a: 2", "a: 3"),
    );
}

#[test]
fn lists_with_commas() {
    let lines = "{\n  \"a\": [\n    \"x\", // one\n    \"y\" // two\n  ]\n}\n";
    becomes(
        add(Json, lines, "/a", &text("z")),
        "{\n  \"a\": [\n    \"x\", // one\n    \"y\", // two\n    \"z\"\n  ]\n}\n",
    );
    becomes(
        take(Json, lines, "/a/0"),
        "{\n  \"a\": [\n    \"y\" // two\n  ]\n}\n",
    );
    becomes(
        take(Json, lines, "/a/1"),
        "{\n  \"a\": [\n    \"x\" // one\n  ]\n}\n",
    );
    let trailing = "a = [\n\t1,\n\t2, # two\n]\n";
    becomes(
        add(Toml, trailing, "/a", &written("3")),
        "a = [\n\t1,\n\t2, # two\n\t3,\n]\n",
    );
    becomes(take(Toml, trailing, "/a/1"), "a = [\n\t1,\n]\n");
    for (before, more, less) in [
        ("[1, 2]", "[1, 2, 3]", "[1]"),
        ("[1,2]", "[1,2,3]", "[1]"),
        ("[1, 2,]", "[1, 2, 3,]", "[1,]"),
        ("[ 1, 2 ]", "[ 1, 2, 3 ]", "[ 1 ]"),
        ("[1\n,2]", "[1\n,2,3]", "[1\n]"),
        ("[1, 2 /* two */]", "[1, 2, 3 /* two */]", "[1 /* two */]"),
    ] {
        becomes(add(Json, before, "", &written("3")), more);
        becomes(take(Json, before, "/1"), less);
    }
    becomes(
        add(Json, "{\"a\": []}", "/a", &typed("x")),
        "{\"a\": [\"x\"]}",
    );
    becomes(add(Json, "[ ]", "", &typed("true")), "[true]");
    becomes(
        add(Json, "[\n  // none yet\n]", "", &typed("1")),
        "[1\n  // none yet\n]",
    );
    becomes(take(Json, "[\n  \"x\"\n]", "/0"), "[]");
    assert_eq!(add(Json, "[{}]", "", &text("x")), Err(Refused::NotSimple));
    assert_eq!(add(Json, "[[1]]", "", &text("x")), Err(Refused::NotSimple));
    // Numbers in several rows.
    becomes(
        add(Json, "[\n  1, 2,\n  3, 4\n]", "", &written("5")),
        "[\n  1, 2,\n  3, 4, 5\n]",
    );
}

#[test]
fn text_in_toml() {
    let before = "a = 'C:\\x' # path\nb = \"\"\"\none\ntwo\"\"\"\nc = '''x'''\nd.e = \"y\"\nf = 1979-05-27\n";
    becomes(
        set(Toml, before, "/a", &text("D:\\y")),
        &before.replace("C:\\x", "D:\\y"),
    );
    becomes(
        set(Toml, before, "/a", &text("it's")),
        &before.replace("'C:\\x'", "\"it's\""),
    );
    becomes(
        set(Toml, before, "/b", &text("one\n\"\"\"\\\"")),
        &before.replace("two", "\"\"\\\"\\\\\\\""),
    );
    becomes(
        set(Toml, before, "/c", &text("x\ny")),
        &before.replace("'''x'''", "'''x\ny'''"),
    );
    becomes(
        set(Toml, before, "/d/e", &text("a\nb\u{1}")),
        &before.replace("\"y\"", "\"a\\nb\\u0001\""),
    );
    becomes(
        set(Toml, before, "/f", &written("1980-01-02")),
        &before.replace("1979-05-27", "1980-01-02"),
    );
    assert!(matches!(
        set(Toml, before, "/f", &written("1980")),
        Err(Refused::NotThat(_))
    ));
    assert_eq!(
        set(Toml, before, "/a", &New::Nothing),
        Err(Refused::NoNothing)
    );
}

#[test]
fn text_in_properties() {
    let before = "#Thu Dec 24\r\n".replace('\r', "")
        + "a=1\nmotd: \\u00A7aHi\nlong = x, \\\n   y\nempty\nlast=x";
    becomes(
        set(Properties, &before, "/motd", &text("§bHé 😀")),
        &before.replace("aHi", "bH\\u00E9 \\uD83D\\uDE00"),
    );
    becomes(
        set(Properties, &before, "/a", &text(" a\\b\nc")),
        &before.replace("a=1", "a=\\ a\\\\b\\nc"),
    );
    becomes(
        set(Properties, &before, "/long", &text("x, z")),
        &before.replace("\\\n   y", "z"),
    );
    becomes(
        set(Properties, &before, "/empty", &text("v")),
        &before.replace("empty", "empty=v"),
    );
    becomes(
        set(Properties, &before, "/last", &text("")),
        &before.replace("last=x", "last="),
    );
    becomes(set(Properties, "a=é\n", "/a", &text("ü")), "a=ü\n");
    becomes(
        set(
            Properties,
            "type=minecraft\\:normal\n",
            "/type",
            &text("minecraft:flat"),
        ),
        "type=minecraft\\:flat\n",
    );
}

#[test]
fn text_in_ini() {
    let before = "a = 1 ; one\nb=\"x y\"\nc=\nd =\nurl = http://a/#b\n";
    becomes(
        set(Ini, before, "/a", &text("two words")),
        &before.replace("1 ;", "two words ;"),
    );
    becomes(
        set(Ini, before, "/b", &text("it's; fine")),
        &before.replace("x y", "it's; fine"),
    );
    becomes(
        set(Ini, before, "/c", &text("v")),
        &before.replace("c=\n", "c= v\n"),
    );
    becomes(
        set(Ini, before, "/d", &text("v")),
        &before.replace("d =", "d = v"),
    );
    becomes(
        set(Ini, before, "/url", &text("http://a/#c")),
        &before.replace("#b", "#c"),
    );
    for wrong in ["a ; b", " a", "\"a", "a\nb", "a#b"] {
        assert_eq!(
            set(Ini, before, "/a", &text(wrong)),
            Err(Refused::Unsafe),
            "{wrong}"
        );
    }
    assert_eq!(
        set(Ini, before, "/b", &text("say \"x\"")),
        Err(Refused::Unsafe)
    );
}

#[test]
fn lines_that_go_on_in_ini() {
    let before = "[pytest]\nmarkers =\n    slow: takes long\n    [x]\n\n    fast = is not\nstrict = 1\n[git]\n\ta = 1\n\tb = 2\n";
    let file = read(Ini, before);
    let paths: Vec<String> = (0..file.values().len()).map(|at| file.path(at)).collect();
    assert_eq!(
        paths,
        [
            "",
            "/pytest",
            "/pytest/markers",
            "/pytest/strict",
            "/git",
            "/git/a",
            "/git/b"
        ]
    );
    assert!(matches!(
        set(Ini, before, "/pytest/markers", &text("x")),
        Err(Refused::Locked(_))
    ));
}

#[test]
fn text_in_xml() {
    let before = "<?xml version=\"1.0\"?>\n<!-- c -->\n<a b='x' c=\"y\">\n  <d>\n    old\n  </d><e/><f></f>\n  <g>x <!-- c --> y</g><h><![CDATA[a<b]]></h>\n  <i j=\"k\">v</i>\n</a>\n";
    becomes(
        set(Xml, before, "/a/@b", &text("it's <\"&")),
        &before.replace("'x'", "'it&apos;s &lt;\"&amp;'"),
    );
    becomes(
        set(Xml, before, "/a/d", &text("1 < 2")),
        &before.replace("old", "1 &lt; 2"),
    );
    becomes(
        set(Xml, before, "/a/f", &text("z")),
        &before.replace("<f></f>", "<f>z</f>"),
    );
    becomes(
        set(Xml, before, "/a/h", &text("c<d")),
        &before.replace("a<b", "c<d"),
    );
    becomes(
        set(Xml, before, "/a/i/text()", &text("w")),
        &before.replace(">v<", ">w<"),
    );
    for (path, new) in [
        ("/a/e", "x"),
        ("/a/g", "x"),
        ("/a/h", "]]>"),
        ("/a/d", " x"),
    ] {
        assert!(set(Xml, before, path, &text(new)).is_err(), "{path}");
    }
}

#[test]
fn lists_in_xml() {
    let before = "<p>\n  <m>\n    <i>a</i>\n    <i>b</i> <!-- c -->\n  </m>\n</p>";
    becomes(
        add(Xml, before, "/p/m", &text("c&d")),
        "<p>\n  <m>\n    <i>a</i>\n    <i>b</i>\n    <i>c&amp;d</i> <!-- c -->\n  </m>\n</p>",
    );
    becomes(
        take(Xml, before, "/p/m/i[1]"),
        "<p>\n  <m>\n    <i>b</i> <!-- c -->\n  </m>\n</p>",
    );
}

#[test]
fn a_broken_file_says_where() {
    let all: [(Format, &str, usize); 21] = [
        (Json, "{\n  \"a\": 1\n  \"b\": 2\n}", 2),
        (Json, "{\n  \"a\": 1,\n", 2),
        (Json, "{\n  a: 1\n}", 2),
        (Json, "[1, 2\n}", 2),
        (Json, "[\"a\n]", 1),
        (Json, "{} x", 1),
        (Json, "/* a", 1),
        (Json, "[tru]", 1),
        (Yaml, "a: 1\nb: c: d\n", 2),
        (Yaml, "a:\n\t- b\n", 2),
        (Yaml, "a: 1\nb: [1, 2\n", 2),
        (Yaml, "a: \"x\nb: 1\n", 1),
        (Yaml, "a: *none\n", 1),
        (Toml, "a = 1\nb = \n", 2),
        (Toml, "a = 1\na = 2\n", 2),
        (Toml, "[a]\nb = 1\n[a]\n", 3),
        (Toml, "a = [1\n", 1),
        (Ini, "a = 1\n[b\n", 2),
        (Xml, "<a>\n<b></a>", 2),
        (Xml, "<a>\n  x & y\n</a>", 2),
        (Xml, "<a>\n", 1),
    ];
    for (format, before, line) in all {
        let e = File::read(before, format).expect_err(before);
        assert!(
            (e.line as i64 - line as i64).abs() <= i64::from(format == Yaml),
            "{before:?}: {e}"
        );
        assert!(!e.why.is_empty() && !e.why.contains('\u{2014}'), "{e}");
        if format != Yaml {
            assert_eq!(e.line, line, "{before:?}: {e}");
        }
    }
}

#[test]
fn an_empty_file_is_not_broken() {
    for format in [Json, Json5, Yaml, Toml, Properties, Ini, Xml] {
        for before in ["", "\n", "  \n\n"] {
            assert_eq!(read(format, before).values().len(), 1, "{format:?}");
        }
    }
    assert_eq!(read(Yaml, "# only words\n").values().len(), 1);
    becomes(
        set(Yaml, "# only words\n", "", &text("no")),
        "# only words\n\"no\"",
    );
    becomes(set(Json, "", "", &text("x")), "\"x\"");
    becomes(set(Yaml, "", "", &written("80")), "80");
    becomes(set(Yaml, "80", "", &text("no")), "\"no\"");
    becomes(set(Yaml, "\"no\"", "", &written("80")), "80");
}

#[test]
fn addresses() {
    let file = read(
        Json,
        "{\"a\": {\"b.c\": [1, {\"d[2]\": 2}]}, \"x\": 1, \"x\": 2}",
    );
    for at in 0..file.values().len() {
        assert_eq!(file.find(&file.path(at)), Ok(at));
    }
    assert!(file.find("/a/b.c/1/d[2]").is_ok());
    let said = |path: &str| file.find(path).unwrap_err().to_string();
    assert_eq!(
        said("/x"),
        "There is more than one x, on lines 1 and 1. Say which, as in x[1]."
    );
    assert_eq!(said("/a/nope"), "There is no nope in /a. It has b.c.");
    assert_eq!(
        said("/nope"),
        "There is no nope in the file. It has a, x[1], x[2]."
    );
    assert!(file.find("/x[3]").is_err());
}

#[test]
fn deep_ones_do_not_end_the_program() {
    let deep = 50_000;
    let json = format!("{}1{}", "[".repeat(deep), "]".repeat(deep));
    assert_eq!(read(Json, &json).values().len(), deep + 1);
    let _ = File::read(&json, Yaml);
    let _ = File::read(&format!("a = {json}"), Toml);
    let xml = format!("{}{}", "<a>".repeat(deep), "</a>".repeat(deep));
    let _ = File::read(&xml, Xml);
}

#[test]
fn a_file_made_to_take_long_does_not() {
    let start = std::time::Instant::now();
    let laughs: String = (1..10)
        .map(|i| format!("<!ENTITY l{i} \"{}\">", format!("&l{};", i - 1).repeat(10)))
        .collect();
    let laughs = format!("<!DOCTYPE a [<!ENTITY l0 \"ha\">{laughs}]><a>&l9;</a>");
    let _ = File::read(&laughs, Xml);
    // Each of these lists has to be read again.
    let strict = (0..3000)
        .map(|i| format!("k{i}: [\n  \"x\"\n]\n"))
        .collect::<String>();
    let _ = File::read(&strict, Yaml);
    let aliases: String = (1..30)
        .map(|i| format!("a{i}: &a{i} [{}]\n", format!("*a{},", i - 1).repeat(9)))
        .collect();
    let _ = File::read(&format!("a0: &a0 x\n{aliases}"), Yaml);
    for sign in [
        "[", "{", "\"", "- ", "? ", "&a ", "<a ", "a.", "[a]\n", "'''", "\\",
    ] {
        let many = sign.repeat(20_000);
        for format in [Json, Json5, Yaml, Toml, Properties, Ini, Xml] {
            let _ = File::read(&many, format);
        }
    }
    assert!(start.elapsed().as_secs() < 40, "{:?}", start.elapsed());
    println!("{:?}", start.elapsed());
}
