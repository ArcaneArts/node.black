//! Every driver there is, apart from the examples. A new one is a line in `all`,
//! and one in `Cargo.toml`.

use nbk_domain::Domains;
use nbk_driver::Driver;
use nbk_formats::Apart;
use nbk_formats::film::Films;
use nbk_mail::{Mail, Reader};
use nbk_tree::Kinds;
use std::net::SocketAddr;
use std::sync::Arc;

/// All of them. `formats` reads files from strangers, in a process of its own.
/// `dns` is where this server answers questions about names, if it does.
pub fn all(formats: &Apart, dns: Option<SocketAddr>) -> Vec<Arc<dyn Driver>> {
    vec![
        Arc::new(
            nbk_files::Files::default()
                .apart(formats.clone())
                .films(Films::default()),
        ),
        Arc::new(nbk_notes::Notes),
        Arc::new(nbk_users::Users),
        Arc::new(Mail::new(Reader::Apart(formats.clone()))),
        Arc::new(nbk_calendar::Calendars::default().apart(formats.clone())),
        Arc::new(nbk_chat::Chat),
        Arc::new(nbk_repository::Repositories::default()),
        Arc::new(nbk_table::Tables),
        Arc::new(nbk_form::Forms),
        Arc::new(nbk_computer::Computers),
        Arc::new(Domains::default().answering(dns)),
    ]
}

/// The kinds the core makes by itself.
pub fn kinds() -> Kinds {
    Kinds {
        top: "folder".into(),
        users: "folder".into(),
        user: "user".into(),
        file: "file".into(),
    }
}
