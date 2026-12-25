//! What we write to people.

/// The letter somebody gets right after booking.
pub fn booked(name: &str, when: &str, boat: u8, link: &str) -> String {
    format!(
        "Hello {name},\n\n\
         you are in boat {boat} on {when}. Please come ten minutes earlier.\n\n\
         Bring something warm. We have the life jackets.\n\n\
         If you cannot come: {link}\n\n\
         Tidewater\n"
    )
}

/// The one the evening before.
pub fn tomorrow(name: &str, when: &str) -> String {
    format!(
        "Hello {name},\n\n\
         see you tomorrow at {when}. If the wind is too strong, you hear from us at seven.\n\n\
         Tidewater\n"
    )
}
