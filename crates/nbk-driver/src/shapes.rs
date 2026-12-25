//! The shapes that several kinds can fit, which is how an app finds what it
//! shows. The Calendar app looks for `events` and never for a particular
//! driver, so a table whose tasks have a date appears in it.
//!
//! A kind says in [`Kind::provides`](crate::Kind::provides) which of its fields
//! is which.

/// One shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    /// Its name.
    pub id: &'static str,
    /// Its fields, and whether a kind must have them.
    pub fields: &'static [(&'static str, bool)],
}

/// The shape of a name that addresses can end in, `example.org` in
/// `sam@example.org`, and the shape of such an address. The core goes by these two
/// when something comes for an address.
pub const REALMS: &str = "domains";
/// See [`REALMS`].
pub const ADDRESSES: &str = "addresses";

/// Every shape there is.
pub const SHAPES: &[Shape] = &[
    // Something at a time. `start` and `end` hold a Time, or a Date for whole
    // days. `repeats` is an RRULE. `who` are the people it is about.
    Shape {
        id: "events",
        fields: &[
            ("title", true),
            ("start", true),
            ("end", false),
            ("repeats", false),
            ("place", false),
            ("who", false),
        ],
    },
    // Something to do. `done` holds a Bool. `due` a Time or a Date.
    Shape {
        id: "tasks",
        fields: &[
            ("title", true),
            ("done", true),
            ("due", false),
            ("who", false),
        ],
    },
    // Something said to others. `from` holds a user or an address.
    Shape {
        id: "messages",
        fields: &[
            ("text", true),
            ("from", true),
            ("at", true),
            ("title", false),
        ],
    },
    // A person who may have no account here.
    Shape {
        id: "people",
        fields: &[
            ("name", true),
            ("email", false),
            ("phone", false),
            ("user", false),
        ],
    },
    // Another computer, or a part of one, that does work. `tags` is what people
    // said it is good for, and `own` what it says itself. Both hold texts.
    Shape {
        id: "machines",
        fields: &[
            ("system", true),
            ("tags", true),
            ("own", true),
            ("version", false),
            ("processor", false),
            ("cores", false),
            ("memory", false),
        ],
    },
    // A name on the internet that is looked after here, such as `example.org`.
    // Small letters, the way it goes over the wire, and no dot at the end. `post`
    // is there if it has mail here, and says how that is sent: the `host` that it
    // comes from, the `selector` of the key `dkim` that signs it, `daily` for how
    // many people one inbox may write to, and `relay_host`, `relay_port`,
    // `relay_tls`, `relay_user` with the secret `relay_password` if another server
    // sends it.
    Shape {
        id: REALMS,
        fields: &[("name", true), ("post", false)],
    },
    // An address on one of them, such as `sam@example.org`, and the node that takes
    // what is sent there and may write from it. In small letters. `*@example.org`
    // is everything that nobody else has. It only counts in the node that has the
    // domain. A kind with these has an action `add_address` that takes the `name` in
    // front of the `@` and what it leads `to`, for a screen of the other kind.
    Shape {
        id: ADDRESSES,
        fields: &[("address", true), ("to", true)],
    },
    // A proposed change to code. `state` is `open`, `merged` or `closed`.
    Shape {
        id: "changes",
        fields: &[
            ("title", true),
            ("state", true),
            ("from", false),
            ("at", false),
        ],
    },
];

/// Finds a shape.
pub fn shape(id: &str) -> Option<&'static Shape> {
    SHAPES.iter().find(|s| s.id == id)
}
