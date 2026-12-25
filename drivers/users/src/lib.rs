//! An account in the tree. It opens as the folder of whoever it belongs to. The
//! account itself is the core's, because every access check needs it.

use nbk_driver::*;

/// Adds the `user` kind.
pub struct Users;

#[async_trait]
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

    async fn scrape(&self, cx: &Cx, _item: &Item) -> Result<Vec<Piece>> {
        Ok(vec![Piece {
            title: cx.node.name.clone(),
            ..Piece::default()
        }])
    }
}
