//! MCP and the generated clients read the contract's types as JSON Schema.

use nbk_driver::{CONTRACT, Error, Level, Manifest, Value};
use schemars::schema_for;

#[test]
fn a_manifest_is_described_down_to_its_smallest_part() {
    let schema = Value::from(schema_for!(Manifest));
    for part in ["Kind", "RecordDef", "FieldDef", "Holds", "ActionDef"] {
        let found = &schema["$defs"][part];
        assert!(found["description"].is_string(), "{part} is not described");
    }
    let contract = &schema["properties"]["contract"];
    assert_eq!(contract["type"], "integer", "contract {CONTRACT}");
}

#[test]
fn names_are_the_ones_that_are_sent() {
    let levels = Value::from(schema_for!(Level)).to_string();
    for level in [Level::Read, Level::Write, Level::Admin] {
        let sent = serde_json::to_string(&level).unwrap();
        assert!(levels.contains(&sent), "{sent} is not in {levels}");
    }
    let errors = Value::from(schema_for!(Error)).to_string();
    let sent = serde_json::to_value(Error::unsupported("this")).unwrap();
    assert!(errors.contains(&sent["error"].to_string()), "{errors}");
}
