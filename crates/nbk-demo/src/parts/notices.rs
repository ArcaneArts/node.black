//! Who asked for access, and how far everybody has read their notices. The
//! notices themselves come from everything else that happens.

use crate::Size;
use crate::script::Script;
use nbk_driver::json;

pub fn write(s: &mut Script) {
    let ask =
        |path: &str, message: &str| json!({ "ref": path, "level": "read", "message": message });
    if s.size == Size::Normal {
        // Claude tried once and was told no, as it says in its notes.
        let why = "The brief mentions the lease. May I read it, to check the date?";
        s.run(s.at(-7, 14, 10), "claude", "ask_access", ask("/legal", why));
        let no = json!({ "ref": "/legal", "user": "claude" });
        s.run(s.at(-7, 15, 0), "dana", "refuse_access", no);
        // This one still waits.
        let why = "Kell says I never paid the oarlocks. Which invoice was that?";
        s.run(s.ago(115), "lee", "ask_access", ask("/money/invoices", why));
    }
    // Everything before this was read.
    for (who, minutes) in [
        ("dana", 110),
        ("sam", 100),
        ("lee", 200),
        ("mika", 80),
        ("ines", 180),
        ("jo", 70),
        ("noor", 300),
    ] {
        s.run(s.ago(minutes), who, "see_notices", json!({}));
    }
}
