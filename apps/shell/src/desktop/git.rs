//! Whoever works in a checkout pushes with their own Git, from a terminal or an editor. It needs a
//! key for that, and gets it from this program, which Git starts for the question. So the key stays
//! in the keychain, and nobody types one.

use crate::line;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// The word that says that Git is asking.
const WORD: &str = "git-credential";

/// What Git runs in a checkout of ours. `all` is the folder with everything of this app.
pub(crate) fn helper(all: &Path) -> Option<String> {
    let program = std::env::current_exe().ok()?;
    let all = all.to_str()?;
    Some(nbk_checkout::command(&program, &[WORD, all]))
}

/// Answers Git, if that is why this program was started. Nothing else of the app begins then.
pub(crate) fn asked(app: &str) -> bool {
    let mut words = std::env::args().skip(1);
    if words.next().as_deref() != Some(WORD) {
        return false;
    }
    let (Some(all), Some(what)) = (words.next().map(PathBuf::from), words.next()) else {
        return true;
    };
    let mut said = String::new();
    let _ = std::io::stdin().read_to_string(&mut said);
    if let Some((address, user, key)) = line::who_is_here(&all, app)
        && let Some(answer) = nbk_checkout::answer(&what, &said, &address, &user, &key)
    {
        let _ = std::io::stdout().write_all(answer.as_bytes());
    }
    true
}
