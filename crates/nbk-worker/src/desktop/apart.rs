//! The screen of a Mac or of Windows, through libraries that know the system.
//!
//! macOS asks its owner to allow two things for the program that runs `nbk`: seeing
//! the screen, and controlling it. Until they did, both fail here and say where that
//! is.

use super::{Act, Bar, May, Picture, Screen, words};
use crate::Result;
use arboard::Clipboard;
use enigo::{Axis, Coordinate, Direction, Enigo, Key, Keyboard as _, Mouse as _, Settings};
use nbk_link::screen::{Button, Monitor, Shape};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

/// How the program that shows the bar ends if somebody pressed its button.
const ENDED: i32 = 7;
/// How long it may take until it is certain that the bar stays.
const BEGINS: Duration = Duration::from_millis(400);

#[cfg(target_os = "macos")]
const ALLOW_CONTROL: &str = "You can only look. Whoever sits there can allow more for the app \
     that runs nbk, in System Settings, Privacy & Security, Accessibility";
#[cfg(not(target_os = "macos"))]
const ALLOW_CONTROL: &str = "this computer does not let its mouse and keyboard be used";
#[cfg(target_os = "macos")]
const ALLOW_SEEING: &str = "macOS hides the windows. Whoever sits there can allow them for the app \
     that runs nbk, in System Settings, Privacy & Security, Screen & System Audio Recording";
#[cfg(not(target_os = "macos"))]
const ALLOW_SEEING: &str = "this computer does not show its screen";
#[cfg(target_os = "macos")]
const ALLOW_BOTH: &str = "macOS hides the windows and lets you only look. Whoever sits there can \
     allow both for the app that runs nbk: Privacy & Security, Screen & System Audio Recording \
     and Accessibility";
#[cfg(not(target_os = "macos"))]
const ALLOW_BOTH: &str = ALLOW_SEEING;

/// How long a screen that sleeps may take to come back.
#[cfg(target_os = "macos")]
const WAKES: Duration = Duration::from_secs(6);

pub(super) struct Desk {
    monitors: Vec<xcap::Monitor>,
    /// Not there if this computer does not allow it, and then looking alone works.
    hands: Option<Enigo>,
    clipboard: Option<Clipboard>,
    /// Which of the keys are held that make a command of a letter.
    held: Vec<String>,
}

impl Desk {
    pub(super) fn open() -> Result<Self> {
        #[cfg(target_os = "macos")]
        wake();
        Ok(Self {
            monitors: vec![],
            hands: new_hands().ok(),
            clipboard: Clipboard::new().ok(),
            held: vec![],
        })
    }

    fn hands(&mut self) -> Result<&mut Enigo> {
        if self.hands.is_none() {
            self.hands = Some(new_hands()?);
        }
        self.hands.as_mut().ok_or_else(|| ALLOW_CONTROL.into())
    }

    /// How many dots of the picture one step of the mouse is.
    fn scale(&self, monitor: usize) -> Result<(f64, i32, i32)> {
        let one = self.monitors.get(monitor).ok_or("that screen is gone")?;
        let dots = match cfg!(target_os = "macos") {
            true => one.scale_factor().map_err(words)?.into(),
            false => 1.0,
        };
        Ok((dots, one.x().map_err(words)?, one.y().map_err(words)?))
    }
}

fn new_hands() -> Result<Enigo> {
    // It would ask on that screen each time somebody looks from elsewhere.
    let how = Settings {
        open_prompt_to_get_permissions: false,
        ..Settings::default()
    };
    Enigo::new(&how).map_err(|_| ALLOW_CONTROL.to_owned())
}

/// A Mac whose display sleeps has no screens at all. This wakes it, the way a key would,
/// and keeps it awake for as long as this program runs.
#[cfg(target_os = "macos")]
fn wake() {
    let us = std::process::id().to_string();
    let awake = Command::new("/usr/bin/caffeinate")
        .args(["-d", "-u", "-w", &us])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let since = std::time::Instant::now();
    while awake.is_ok()
        && since.elapsed() < WAKES
        && xcap::Monitor::all().is_ok_and(|all| all.is_empty())
    {
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn key_of(key: &str) -> Option<Key> {
    let mut signs = key.chars();
    if let (Some(one), None) = (signs.next(), signs.next()) {
        return Some(match one {
            ' ' => Key::Space,
            // With shift held it is the same key.
            one => Key::Unicode(one.to_lowercase().next().unwrap_or(one)),
        });
    }
    Some(match key {
        "Enter" => Key::Return,
        "Tab" => Key::Tab,
        "Backspace" => Key::Backspace,
        "Escape" => Key::Escape,
        "Delete" => Key::Delete,
        "ArrowLeft" => Key::LeftArrow,
        "ArrowUp" => Key::UpArrow,
        "ArrowRight" => Key::RightArrow,
        "ArrowDown" => Key::DownArrow,
        "Home" => Key::Home,
        "End" => Key::End,
        "PageUp" => Key::PageUp,
        "PageDown" => Key::PageDown,
        "Shift" => Key::Shift,
        "Control" => Key::Control,
        "Alt" => Key::Alt,
        "Meta" => Key::Meta,
        "CapsLock" => Key::CapsLock,
        "F1" => Key::F1,
        "F2" => Key::F2,
        "F3" => Key::F3,
        "F4" => Key::F4,
        "F5" => Key::F5,
        "F6" => Key::F6,
        "F7" => Key::F7,
        "F8" => Key::F8,
        "F9" => Key::F9,
        "F10" => Key::F10,
        "F11" => Key::F11,
        "F12" => Key::F12,
        _ => return None,
    })
}

impl Screen for Desk {
    fn may(&mut self, control: bool) -> May {
        let act = self.hands().is_ok();
        // The picture goes anyway. Without this, macOS gives one with nothing but the
        // wallpaper in it, and nobody would know why.
        #[cfg(target_os = "macos")]
        let sees = objc2_core_graphics::CGPreflightScreenCaptureAccess();
        #[cfg(not(target_os = "macos"))]
        let sees = true;
        let lacks = match (sees, act || !control) {
            (true, true) => None,
            (true, false) => Some(ALLOW_CONTROL),
            (false, true) => Some(ALLOW_SEEING),
            (false, false) => Some(ALLOW_BOTH),
        };
        let lacks = lacks.map(str::to_owned);
        May { act, lacks }
    }

    fn monitors(&mut self) -> Result<Vec<Monitor>> {
        self.monitors = xcap::Monitor::all().map_err(words)?;
        let mut out = Vec::new();
        for (i, one) in self.monitors.iter().enumerate() {
            let dots = match cfg!(target_os = "macos") {
                true => one.scale_factor().map_err(words)?,
                false => 1.0,
            };
            let long = |points: u32| (points as f32 * dots).round() as u32;
            let name = one.name().map(|name| nbk_link::words::tidy(&name));
            let name = name.ok().filter(|name| !name.is_empty());
            out.push(Monitor {
                name: name.unwrap_or_else(|| format!("Screen {}", i + 1)),
                width: long(one.width().map_err(words)?),
                height: long(one.height().map_err(words)?),
            });
        }
        Ok(out)
    }

    fn picture(&mut self, monitor: usize) -> Result<Picture> {
        let one = self.monitors.get(monitor).ok_or("that screen is gone")?;
        let got = one.capture_image();
        let got = got.map_err(|e| format!("{ALLOW_SEEING} ({e})"))?;
        let (width, height) = (got.width() as usize, got.height() as usize);
        let dots = got.as_raw().chunks_exact(4);
        let dots = dots.map(|dot| u32::from_be_bytes([0, dot[0], dot[1], dot[2]]));
        Ok(Picture {
            width,
            height,
            dots: dots.collect(),
        })
    }

    fn pointer(&mut self, monitor: usize) -> Option<(i32, i32)> {
        let (dots, left, top) = self.scale(monitor).ok()?;
        let (x, y) = self.hands.as_ref()?.location().ok()?;
        let at = |step: i32, from: i32| (f64::from(step - from) * dots) as i32;
        Some((at(x, left), at(y, top))).filter(|(x, y)| *x >= 0 && *y >= 0)
    }

    fn shape(&mut self) -> Option<Option<Shape>> {
        // Neither library knows it. The app draws an arrow.
        None
    }

    fn act(&mut self, monitor: usize, act: &Act) -> Result<()> {
        let (dots, left, top) = self.scale(monitor)?;
        if let Act::Key(key, down) = act
            && ["Control", "Alt", "Meta"].contains(&&**key)
        {
            self.held.retain(|one| one != key);
            if *down {
                self.held.push(key.clone());
            }
        }
        let is_command = !self.held.is_empty();
        let hands = self.hands()?;
        let way = |down: &bool| match down {
            true => Direction::Press,
            false => Direction::Release,
        };
        let done = match act {
            Act::Move(x, y) => {
                let step = |dot: i32, from: i32| (f64::from(dot) / dots) as i32 + from;
                hands.move_mouse(step(*x, left), step(*y, top), Coordinate::Abs)
            }
            Act::Button(button, down) => {
                let button = match button {
                    Button::Left => enigo::Button::Left,
                    Button::Middle => enigo::Button::Middle,
                    Button::Right => enigo::Button::Right,
                };
                hands.button(button, way(down))
            }
            Act::Wheel(x, y) => {
                let down = match y {
                    0 => Ok(()),
                    y => hands.scroll(*y, Axis::Vertical),
                };
                match x {
                    0 => down,
                    x => down.and_then(|()| hands.scroll(*x, Axis::Horizontal)),
                }
            }
            // What this computer cannot type is no reason to end it. They see that it
            // is not there.
            Act::Key(..) | Act::Text(_) => {
                let _ = match act {
                    // They mean the sign, however their own keyboard is laid out.
                    Act::Key(key, down) if key.chars().count() == 1 && !is_command => {
                        if *down {
                            hands.text(key)
                        } else {
                            Ok(())
                        }
                    }
                    Act::Key(key, down) => match key_of(key) {
                        Some(key) => hands.key(key, way(down)),
                        None => Ok(()),
                    },
                    Act::Text(text) => hands.text(text),
                    _ => Ok(()),
                };
                return Ok(());
            }
        };
        done.map_err(words)
    }

    fn copied(&mut self) -> Option<String> {
        self.clipboard.as_mut()?.get_text().ok()
    }

    fn copy(&mut self, text: &str) -> Result<()> {
        let clipboard = self.clipboard.as_mut();
        let clipboard = clipboard.ok_or("the clipboard of this computer cannot be reached")?;
        clipboard.set_text(text).map_err(words)
    }
}

/// Shows the bar with what every Mac has: a script that may use its windows. It stays
/// above everything, on every desktop, and never takes the keyboard.
#[cfg(target_os = "macos")]
const SHOWS: &str = r#"
ObjC.import('Cocoa');
function run(argv) {
  const app = $.NSApplication.sharedApplication;
  app.setActivationPolicy($.NSApplicationActivationPolicyAccessory);
  const [wide, high] = [Math.min(760, 190 + argv[1].length * 8), 34];
  const screen = $.NSScreen.mainScreen.visibleFrame;
  const at = $.NSMakeRect(screen.origin.x + (screen.size.width - wide) / 2, screen.origin.y + screen.size.height - high - Number(argv[0]) * (high + 2), wide, high);
  const panel = $.NSPanel.alloc.initWithContentRectStyleMaskBackingDefer(at, $.NSWindowStyleMaskBorderless | $.NSWindowStyleMaskNonactivatingPanel, $.NSBackingStoreBuffered, false);
  panel.level = $.NSScreenSaverWindowLevel;
  panel.collectionBehavior = $.NSWindowCollectionBehaviorCanJoinAllSpaces | $.NSWindowCollectionBehaviorFullScreenAuxiliary | $.NSWindowCollectionBehaviorStationary;
  panel.hidesOnDeactivate = false;
  panel.backgroundColor = $.NSColor.colorWithSRGBRedGreenBlueAlpha(0.7, 0.14, 0.09, 1);
  ObjC.registerSubclass({ name: 'NbkEnds', methods: {
    'end:': { types: ['void', ['id']], implementation: () => { $.exit(7); } },
    'look:': { types: ['void', ['id']], implementation: () => { if ($.getppid() === 1) $.exit(0); panel.orderFrontRegardless; } },
  } });
  const ends = $.NbkEnds.alloc.init;
  const line = $.NSTextField.labelWithString(argv[1]);
  line.textColor = $.NSColor.whiteColor;
  line.font = $.NSFont.systemFontOfSizeWeight(13, 0.3);
  line.frame = $.NSMakeRect(16, 8, wide - 120, 18);
  const button = $.NSButton.buttonWithTitleTargetAction('End it', ends, 'end:');
  button.frame = $.NSMakeRect(wide - 96, 4, 84, 26);
  panel.contentView.addSubview(line);
  panel.contentView.addSubview(button);
  panel.orderFrontRegardless;
  $.NSTimer.scheduledTimerWithTimeIntervalTargetSelectorUserInfoRepeats(0.5, ends, 'look:', null, true);
  app.run;
}
"#;

/// The same on Windows.
#[cfg(not(target_os = "macos"))]
const SHOWS: &str = r#"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$line = [Console]::In.ReadLine()
$from = [int][Console]::In.ReadLine()
$row = [int][Console]::In.ReadLine()
$form = New-Object Windows.Forms.Form
$form.FormBorderStyle = 'None'; $form.TopMost = $true; $form.ShowInTaskbar = $false
$form.StartPosition = 'Manual'; $form.BackColor = [Drawing.Color]::FromArgb(180, 35, 24)
$wide = [Math]::Min(760, 190 + $line.Length * 8)
$area = [Windows.Forms.Screen]::PrimaryScreen.WorkingArea
$form.SetBounds($area.X + ($area.Width - $wide) / 2, $area.Y + $row * 36, $wide, 34)
$label = New-Object Windows.Forms.Label
$label.Text = $line; $label.UseMnemonic = $false; $label.ForeColor = 'White'
$label.SetBounds(16, 9, $wide - 120, 18)
$button = New-Object Windows.Forms.Button
$button.Text = 'End it'; $button.BackColor = 'White'; $button.SetBounds($wide - 96, 4, 84, 26)
$button.Add_Click({ [Environment]::Exit(7) })
$form.Controls.Add($label); $form.Controls.Add($button)
$timer = New-Object Windows.Forms.Timer
$timer.Interval = 500; $timer.Add_Tick({
  if (-not (Get-Process -Id $from -ErrorAction SilentlyContinue)) { [Environment]::Exit(0) }
  $form.TopMost = $false; $form.TopMost = $true
})
$timer.Start()
$form.Add_FormClosing({ [Environment]::Exit(7) })
[void]$form.ShowDialog()
"#;

pub(super) struct Line(Child);

/// What starts a script on a Mac. The text begins with what somebody calls themselves.
/// With a `-` in front, it would be an option for that program, such as `-e` with a
/// script of theirs. After the row, which is no option, nothing is one any more.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn script<'a>(shows: &'a str, text: &'a str, row: &'a str) -> [&'a str; 6] {
    ["-l", "JavaScript", "-e", shows, row, text]
}

impl Line {
    pub(super) fn show(text: &str, row: usize) -> Result<Self> {
        let row = row.to_string();
        let mut command;
        if cfg!(target_os = "macos") {
            command = Command::new("/usr/bin/osascript");
            command.args(script(SHOWS, text, &row));
        } else {
            command = Command::new("powershell");
            command.args(["-NoProfile", "-STA", "-Command", SHOWS]);
        }
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut child = command.spawn().map_err(words)?;
        if let Some(stdin) = &mut child.stdin {
            // As text it reads, and never as a part of the script.
            let lines = format!("{text}\n{}\n{row}\n", std::process::id());
            let _ = std::io::Write::write_all(stdin, lines.as_bytes());
        }
        let mut it = Self(child);
        std::thread::sleep(BEGINS);
        match it.ended()? {
            true => Err(super::ENDED_IT.into()),
            false => Ok(it),
        }
    }
}

impl Bar for Line {
    fn ended(&mut self) -> Result<bool> {
        match self.0.try_wait().map_err(words)? {
            None => Ok(false),
            Some(status) if status.code() == Some(ENDED) => Ok(true),
            Some(_) => Err(
                "whoever sits at that computer could not see that somebody looks. \
                            The program there has to be started by whoever is signed in"
                    .into(),
            ),
        }
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The script only says what it was given, and shows nothing.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_name_is_never_a_script() {
        let says = "function run(argv) { return argv.length + ' ' + argv[1]; }";
        for name in [
            "Sam",
            "-econsole.log('owned ' + 6 * 7);//",
            "-e",
            "-l",
            "--",
            "-i",
            "-s",
            "'; console.log(1); '",
        ] {
            let text = format!("{name} controls this screen");
            let mut run = Command::new("/usr/bin/osascript");
            let done = run.args(script(says, &text, "0")).output().unwrap();
            let said = String::from_utf8(done.stdout).unwrap();
            assert_eq!(said.trim_end(), format!("2 {text}"), "{name}");
            assert!(done.stderr.is_empty(), "{name}");
        }
    }

    #[test]
    fn what_is_missing_arrives_whole() {
        for text in [ALLOW_CONTROL, ALLOW_SEEING, ALLOW_BOTH] {
            assert_eq!(nbk_link::words::tidy(text), text);
        }
    }
}
