//! Where people are, as far as the clock goes.
//!
//! Every call can say the time zone of the device it comes from. "Today" is then
//! the day that device shows. The account keeps one as well, for whatever happens
//! with nobody there: a reminder, a rule at nine. It follows the device a person
//! used last, until they choose one.

use crate::Inner;
use crate::people::Me;
use jiff::tz::TimeZoneDatabase;
use nbk_core::{ConnectionKind, Does, Error, Level, Op, Result};
use std::sync::OnceLock;

/// What counts if nobody said anything.
pub(crate) const UTC: &str = "UTC";

/// A zone the way it is written in the list, or `None` if it is not in there.
/// The list is in the program, so it is the same on every computer.
pub(crate) fn known(zone: &str) -> Option<String> {
    static ALL: OnceLock<TimeZoneDatabase> = OnceLock::new();
    let found = ALL.get_or_init(TimeZoneDatabase::bundled).get(zone).ok()?;
    found.iana_name().map(str::to_owned)
}

/// The same for somebody who wants to set it.
pub(crate) fn check(zone: &str) -> Result<String> {
    let wrong = || Error::bad_input("zone", "is not one we know. One looks like Europe/Berlin");
    known(zone).ok_or_else(wrong)
}

impl Me {
    /// The time zone for this call: of the device it comes from, or else of the
    /// account. One that nobody knows is as good as none.
    pub fn zone(&self) -> String {
        let device = self.caller.zone.as_deref().and_then(known);
        device.unwrap_or_else(|| self.person.zone())
    }

    /// Whether this is a person at a device of their own, and not an AI, a script,
    /// or somebody who acts as them.
    pub fn is_in_person(&self) -> bool {
        let kind = self.connection.as_ref().map(|one| one.kind);
        let by_hand = matches!(kind, Some(ConnectionKind::Browser | ConnectionKind::Device));
        by_hand && !self.ai && self.really.is_none()
    }

    /// An error if this is not a person who may say where somebody lives.
    pub fn sets_zone(&self) -> Result<()> {
        match self.is_in_person() {
            true => Ok(()),
            false => {
                let needs = Level::Admin;
                Err(Error::NoAccess { needs })
            }
        }
    }
}

impl Inner {
    /// Lets the account follow the device its owner is using.
    ///
    /// Somebody can have two, in two places. So after the first time it only
    /// counts if they do something with it. A screen that was left open says by
    /// itself that it is there, and is no sign of anybody.
    ///
    /// Returns whether the account is different now.
    pub fn follow_zone(&self, me: &Me, op: &Op) -> bool {
        let Some(zone) = me.caller.zone.as_deref().and_then(known) else {
            return false;
        };
        let account = &me.person.account;
        if account.zone_chosen || !me.is_in_person() || account.zone.as_ref() == Some(&zone) {
            return false;
        }
        let does = op.about().does == Does::Changes;
        let by_itself = matches!(op, Op::Arrive(_) | Op::Leave(_) | Op::SeeNotices(_));
        if account.zone.is_some() && (!does || by_itself) {
            return false;
        }
        let moved = self.change_account(me.id(), &me.by(None), |account| {
            // They may have chosen one at this very moment.
            if !account.zone_chosen {
                account.zone = Some(zone);
            }
            Ok(())
        });
        // The call itself goes on either way. The next one tries again.
        match moved {
            Ok(_) => true,
            Err(e) => {
                (self.trouble)(&format!("a time zone could not be kept: {e}"));
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zone_is_one_from_the_list() {
        assert_eq!(known("Europe/Berlin").as_deref(), Some("Europe/Berlin"));
        assert_eq!(
            known("america/new_york").as_deref(),
            Some("America/New_York")
        );
        assert_eq!(known("UTC").as_deref(), Some("UTC"));
        for wrong in [
            "",
            "Mars/Base",
            "../etc/passwd",
            "+02:00",
            "Europe/Berlin\n",
        ] {
            assert_eq!(known(wrong), None, "{wrong:?}");
            assert!(check(wrong).is_err());
        }
    }
}
