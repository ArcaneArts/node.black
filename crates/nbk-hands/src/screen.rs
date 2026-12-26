//! A picture of the screen of a computer, and using it for one. For whoever has no
//! screen of their own to look at it all the time, such as an AI or a script.

use crate::Hands;
use base64::Engine as _;
use nbk_core::{Caller, Error, Result, ScreenAct, ScreenShot, Target};
use nbk_driver::json;
use nbk_link::Piece;
use nbk_link::screen::{Ask, Button, Said, Tell, shrinks};
use nbk_link::words::what;
use std::time::Duration;
use tokio::time::{sleep, timeout};

/// How many things can be done at once.
const MOST: usize = 100;
/// The longest that somebody can wait, in milliseconds.
const LONGEST: u32 = 10_000;
/// How long to wait after the last one, so that something comes of it.
const AFTER: Duration = Duration::from_millis(350);
/// Between two steps that belong together. Programs miss what is quicker.
const STEP: Duration = Duration::from_millis(25);
/// How long the computer may take for a picture.
const PATIENCE: Duration = Duration::from_secs(20);
/// The largest that one may be, in bytes.
const LARGEST: usize = 32 << 20;

/// What is told, with a moment after it.
fn steps(acts: Vec<ScreenAct>, by: i32) -> Result<Vec<(Tell, Duration)>> {
    if acts.len() > MOST {
        let why = format!("are too many at once. {MOST} is the most");
        return Err(Error::bad_input("acts", why));
    }
    let mut out = Vec::new();
    let add = |out: &mut Vec<_>, tell: Tell| out.push((tell, STEP));
    let to = |x: i32, y: i32| Tell::Move {
        x: x.saturating_mul(by),
        y: y.saturating_mul(by),
    };
    let button = |button, down| Tell::Button { button, down };
    for act in acts {
        match act {
            ScreenAct::Click {
                x,
                y,
                button: which,
                times,
            } => {
                let which = match which.as_deref() {
                    None | Some("left") => Button::Left,
                    Some("middle") => Button::Middle,
                    Some("right") => Button::Right,
                    Some(_) => {
                        let why = "is left, middle or right";
                        return Err(Error::bad_input("button", why));
                    }
                };
                add(&mut out, to(x, y));
                for _ in 0..times.unwrap_or(1).clamp(1, 3) {
                    add(&mut out, button(which, true));
                    add(&mut out, button(which, false));
                }
            }
            ScreenAct::Move { x, y } => add(&mut out, to(x, y)),
            ScreenAct::Drag { x, y, to_x, to_y } => {
                add(&mut out, to(x, y));
                add(&mut out, button(Button::Left, true));
                // In a few steps, because one jump is no drag to many programs.
                for step in 1..=8 {
                    let part = |from: i32, to: i32| {
                        let way = i64::from(to) - i64::from(from);
                        (i64::from(from) + way * step / 8) as i32
                    };
                    add(&mut out, to(part(x, to_x), part(y, to_y)));
                }
                add(&mut out, button(Button::Left, false));
            }
            ScreenAct::Scroll { x, y, down } => {
                add(&mut out, to(x, y));
                add(&mut out, Tell::Wheel { x: 0, y: down });
            }
            ScreenAct::Type { text } => {
                // A note has an end, and a text need not have one.
                let signs: Vec<char> = text.chars().collect();
                for some in signs.chunks(500) {
                    add(&mut out, Tell::Text(some.iter().collect()));
                }
            }
            ScreenAct::Press { keys } => {
                let keys = keys_of(&keys)?;
                let key = |key: &String, down| Tell::Key {
                    key: key.clone(),
                    down,
                };
                keys.iter().for_each(|one| add(&mut out, key(one, true)));
                keys.iter()
                    .rev()
                    .for_each(|one| add(&mut out, key(one, false)));
            }
            ScreenAct::Wait { milliseconds } => {
                let long = Duration::from_millis(milliseconds.min(LONGEST).into());
                out.push((Tell::Seen(0), long));
            }
        }
    }
    Ok(out)
}

/// `Control+Shift+t` as three keys. A plus by itself is a key too.
fn keys_of(text: &str) -> Result<Vec<String>> {
    let (rest, plus) = match text.strip_suffix('+') {
        Some(rest) => (rest.strip_suffix('+').unwrap_or(rest), true),
        None => (text, false),
    };
    let short = |key: &str| {
        let key = match key.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => "Control",
            "cmd" | "command" | "super" | "win" | "meta" => "Meta",
            "option" | "alt" => "Alt",
            "shift" => "Shift",
            "esc" | "escape" => "Escape",
            "return" | "enter" => "Enter",
            "space" => " ",
            "up" => "ArrowUp",
            "down" => "ArrowDown",
            "left" => "ArrowLeft",
            "right" => "ArrowRight",
            _ => key,
        };
        key.to_owned()
    };
    let mut keys: Vec<String> = rest
        .split('+')
        .filter(|key| !key.is_empty())
        .map(short)
        .collect();
    if plus {
        keys.push("+".into());
    }
    match keys.is_empty() || keys.len() > 5 {
        true => Err(Error::bad_input("keys", "are written like Control+c")),
        false => Ok(keys),
    }
}

impl Hands {
    pub(crate) async fn screen(
        &self,
        caller: &Caller,
        node: &Target,
        screen: usize,
        acts: Vec<ScreenAct>,
    ) -> Result<ScreenShot> {
        // Said before anybody sees a bar on their screen.
        steps(acts.clone(), 1)?;
        let ask = json!(Ask {
            monitor: screen,
            still: true,
        });
        let session = self
            .0
            .dials
            .open_to(caller, node, what::DESKTOP, ask)
            .await?;
        let (to, mut from) = (session.to, session.from);
        let odd = || Error::refused("the computer gave an answer nobody knows");
        let Ok(Said::Open {
            monitors,
            monitor,
            control,
            lacks,
            ..
        }) = serde_json::from_value(session.ready)
        else {
            return Err(odd());
        };
        let one = monitors.get(monitor).filter(|_| monitor == screen);
        let one = one.ok_or_else(|| {
            let last = monitors.len().saturating_sub(1);
            Error::bad_input("screen", format!("is at most {last} on this computer"))
        })?;
        if !control && !acts.is_empty() {
            let why = lacks.map(|lacks| nbk_link::words::tidy(&lacks));
            let why = why.unwrap_or_else(|| "this computer only lets you look".into());
            return Err(Error::refused(why));
        }
        let by = shrinks(one.width);
        let steps = steps(acts, by as i32)?;
        let gone = || Error::Unavailable {
            what: "this computer".into(),
        };
        let does = async {
            let some = !steps.is_empty();
            for (tell, after) in steps {
                to.send(Piece::Note(json!(tell)))
                    .await
                    .map_err(|_| gone())?;
                sleep(after).await;
            }
            if some {
                sleep(AFTER).await;
            }
            let again = Piece::Note(json!(Tell::Again {}));
            to.send(again).await.map_err(|_| gone())?;
            sleep(PATIENCE).await;
            Err(gone())
        };
        let looks = async {
            let (mut long, mut picture) = (None, Vec::new());
            while long.is_none_or(|long| picture.len() < long) {
                match from.recv().await {
                    Some(Ok(Piece::Note(note))) => {
                        if let Ok(Said::Still(some)) = serde_json::from_value(note) {
                            long = Some(some as usize).filter(|long| *long <= LARGEST);
                            long.ok_or_else(odd)?;
                        }
                    }
                    Some(Ok(Piece::Bytes(bytes))) => picture.extend(bytes),
                    Some(Ok(Piece::End)) | None => return Err(gone()),
                    // Cut off, or whoever sits there ended it.
                    Some(Err(why)) => return Err(Error::refused(why)),
                }
            }
            Ok(picture)
        };
        let all = Duration::from_millis(u64::from(LONGEST) * 20);
        let picture = timeout(all, async {
            tokio::select! {
                picture = looks => picture,
                none = does => none,
            }
        });
        let picture = picture.await.map_err(|_| gone())??;
        if !picture.starts_with(b"\x89PNG") {
            return Err(odd());
        }
        Ok(ScreenShot {
            screens: monitors
                .iter()
                .map(|one| nbk_link::words::tidy(&one.name))
                .collect(),
            screen: monitor,
            width: one.width / by,
            height: one.height / by,
            picture: base64::engine::general_purpose::STANDARD.encode(picture),
            lacks: lacks.map(|lacks| nbk_link::words::tidy(&lacks)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_read_the_way_people_write_them() {
        let read = |text: &str| keys_of(text).unwrap().join(" ");
        assert_eq!(read("Enter"), "Enter");
        assert_eq!(read("ctrl+shift+T"), "Control Shift T");
        assert_eq!(read("cmd+space"), "Meta  ");
        assert_eq!(read("+"), "+");
        assert_eq!(read("Control++"), "Control +");
        assert!(keys_of("").is_err() && keys_of("a+b+c+d+e+f").is_err());
    }

    #[test]
    fn places_fit_the_screen_and_not_only_the_picture() {
        let click = ScreenAct::Click {
            x: 10,
            y: 20,
            button: None,
            times: Some(99),
        };
        let told: Vec<_> = steps(vec![click], 3).unwrap();
        assert_eq!(told[0].0, Tell::Move { x: 30, y: 60 });
        // Three times at most.
        assert_eq!(told.len(), 7);
        let far = ScreenAct::Move {
            x: i32::MAX,
            y: i32::MIN,
        };
        assert!(steps(vec![far], 3).is_ok());
        let wait = ScreenAct::Wait {
            milliseconds: u32::MAX,
        };
        assert!(steps(vec![wait.clone()], 1).unwrap()[0].1 <= Duration::from_secs(10));
        assert!(steps(vec![wait; MOST + 1], 1).is_err());
    }
}
