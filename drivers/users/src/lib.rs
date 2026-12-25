//! An account in the tree. It opens as the folder of whoever it belongs to. The
//! account itself is the core's, because every access check needs it.

use nbk_driver::*;

/// Adds the `user` kind.
pub struct Users;

impl Driver for Users {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "users".into(),
            version: "0.1.0".into(),
            contract: CONTRACT,
            kinds: vec![Kind {
                holds_nodes: true,
                ..Kind::file("user", "Person")
            }],
        }
    }
}
