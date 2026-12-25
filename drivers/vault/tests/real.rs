//! A vault on the real core, with a real store: access, undo, a restart, the
//! trash.

use nbk_driver::json;
use nbk_driver_test::Sample;
use nbk_vault::Vaults;
use std::sync::Arc;

#[tokio::test(flavor = "multi_thread")]
async fn passes_the_life_on_the_real_core() {
    // One that asks cannot be used by the people of this test, who never show who
    // they are. `crates/nbk-cli/tests/vault.rs` has that, with the whole program.
    let sample = Sample {
        kind: "vault",
        create: json!({ "ask": false }),
        steps: vec![
            ("set", json!({ "name": "PORT", "value": "1" })),
            (
                "add",
                json!({ "sort": "variable", "title": "A", "value": "b" }),
            ),
            ("open", json!({})),
            ("reveal", json!({ "field": "value" })),
            ("change", json!({ "value": "c" })),
            ("past", json!({})),
            ("export", json!({ "as": "env" })),
            ("rules", json!({ "within": 3600 })),
            ("remove", json!({})),
        ],
    };
    let found = nbk_tree_test::problems(Arc::new(Vaults), vec![sample]).await;
    assert_eq!(found, [""; 0]);
}
