//! Links that show one thing to anybody who has them: `/open/link_…`. The page
//! there is the web app, and what it asks for is below the same address:
//! `/open/link_…/v1/list`. So whatever knows how to talk to a server knows how to
//! talk to a link.
//!
//! The core decides what a link shows. This is the only place that takes the key
//! of one.

use crate::door::Door;
use crate::operations;
use crate::reply::{Reply, is_out};
use axum::extract::{Path, Request, State};
use nbk_core::{Caller, Error};
use std::sync::Arc;

/// Who somebody is that has this link.
async fn find(door: &Door, key: &str) -> Reply<Caller> {
    let caller = door.accounts.open_link(key).await;
    // Whether it ended, was taken back or never was one is nobody's business.
    let gone = |e| {
        if is_out(&e) {
            Error::not_found("this link")
        } else {
            e
        }
    };
    Ok(caller.map_err(gone)?)
}

/// `/open/{key}/v1/{operation}`
pub(crate) async fn operation(
    State(door): State<Arc<Door>>,
    Path((key, id)): Path<(String, String)>,
    request: Request,
) -> Reply {
    let (parts, body) = request.into_parts();
    let caller = find(&door, &key).await?;
    operations::for_link(&door, &caller, &id, parts, body).await
}
