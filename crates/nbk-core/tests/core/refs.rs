use nbk_core::{NodeId, Part, Ref, Target, TreePath};

fn node(id: &str) -> NodeId {
    id.parse().unwrap()
}

#[test]
fn a_ref_comes_back_the_way_it_was() {
    let odd = "a b/c#d/50%/(é)/日本/x?y&z\"'.rs";
    for (it, text) in [
        (Ref::from(node("k29x")), "node:k29x"),
        (
            Ref::path(node("k29x"), "src/main.rs"),
            "node:k29x/src/main.rs",
        ),
        (
            Ref::record(node("k29x"), "event", "ev1"),
            "node:k29x#event/ev1",
        ),
        (
            Ref::record(node("k-2_9"), "event", "a/b@c"),
            "node:k-2_9#event/a/b@c",
        ),
    ] {
        assert_eq!(it.to_string(), text);
        assert_eq!(text.parse(), Ok(it));
    }
    for it in [
        Ref::path(node("k"), odd),
        Ref::record(node("k"), "event", odd),
    ] {
        let text = it.to_string();
        assert!(
            text.is_ascii() && !text.contains([' ', '(', '"', '?']),
            "{text}"
        );
        assert_eq!(text.parse(), Ok(it.clone()));
        let sent = serde_json::to_string(&it).unwrap();
        assert_eq!(serde_json::from_str::<Ref>(&sent).unwrap(), it);
    }
}

#[test]
fn what_is_not_a_ref_is_refused() {
    let long = format!("node:{}", "a".repeat(65));
    for text in [
        "",
        "k29x",
        "node:",
        "node:K29X",
        "node:a b",
        "node:../x",
        "node:a/",
        "node:a//b",
        "node:a/../b",
        "node:a/%2e%2e/b",
        "node:a/./b",
        "node:a/%00",
        "node:a/%f",
        "node:a/%zz",
        "node:a/%ff",
        "node:a#",
        "node:a#event",
        "node:a#event/",
        "node:a#Event/1",
        "node:a#/1",
        &long,
    ] {
        assert!(text.parse::<Ref>().is_err(), "{text:?} was taken for a ref");
    }
}

#[test]
fn refs_are_found_in_a_text() {
    let text = "See [the plan](node:k29x/a%20b.md), node:zz. Or <node:q#event/e1>, \
                not mynode:x, node:NO or node:. *node:em_* node:one node:one";
    let found: Vec<_> = Ref::all_in(text).iter().map(Ref::to_string).collect();
    let expected = [
        "node:k29x/a%20b.md",
        "node:zz",
        "node:q#event/e1",
        "node:em",
        "node:one",
        "node:one",
    ];
    assert_eq!(found, expected);
    assert!(Ref::all_in("nothing here: ünode").is_empty());
}

#[test]
fn a_target_is_a_path_or_a_ref() {
    let path: Target = "/projects/api/".parse().unwrap();
    assert_eq!(path.to_string(), "/projects/api");
    let top: Target = "/".parse().unwrap();
    assert_eq!(top, Target::Path(TreePath::default()));
    let Target::Ref(it) = "node:k#event/1".parse().unwrap() else {
        panic!("not a ref");
    };
    assert!(matches!(it.part, Some(Part::Record { .. })));
    for text in ["projects", "", "//", "/a//b", "/a/../b", "~/x", "http://x"] {
        assert!(text.parse::<Target>().is_err(), "{text:?} was taken");
    }
}
