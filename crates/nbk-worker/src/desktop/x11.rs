//! The screen of a Linux desktop with X11, with nothing but its own protocol: no
//! library has to be there. Wayland is another thing, see `docs/KNOWN.md`.

use super::tiles::png;
use super::{Act, Bar, Picture, Screen, words};
use crate::Result;
use arboard::Clipboard;
use base64::Engine as _;
use font8x8::UnicodeFonts as _;
use nbk_link::screen::{Button, Monitor, Shape};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::{Duration, Instant};
use x11rb::connection::{Connection as _, RequestConnection as _};
use x11rb::protocol::Event;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xfixes::ConnectionExt as _;
use x11rb::protocol::xproto::*;
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

/// The part of Unicode that has signs with their own numbers in X11.
const UNICODE: u32 = 0x0100_0000;
const SHIFT: u32 = 0xffe1;

fn connect() -> Result<(RustConnection, Window)> {
    let (line, screen) = x11rb::connect(None).map_err(|e| {
        format!(
            "this computer has no desktop that this program can reach ({e}). It has to be \
             started by whoever is signed in there"
        )
    })?;
    // An X server that is only there for old programs in Wayland. Its screen is black.
    let inside = line.extension_information("XWAYLAND").map_err(words)?;
    if inside.is_some() {
        return Err("this desktop runs on Wayland, and only X11 can be shown so far".into());
    }
    let root = line.setup().roots[screen].root;
    Ok((line, root))
}

struct Place {
    x: i16,
    y: i16,
    w: u16,
    h: u16,
}

/// The desktop.
pub(super) struct Desk {
    line: RustConnection,
    root: Window,
    places: Vec<Place>,
    /// Which key and level gives which sign.
    keys: HashMap<u32, (u8, bool)>,
    /// A key that nothing is on, for signs that this keyboard does not have.
    spare: Option<u8>,
    per_key: u8,
    clipboard: Option<Clipboard>,
    shape: Option<u32>,
    held_shift: bool,
}

impl Desk {
    pub(super) fn open() -> Result<Self> {
        let (line, root) = connect()?;
        line.xtest_get_version(2, 2)
            .map_err(words)?
            .reply()
            .map_err(words)?;
        line.xfixes_query_version(5, 0)
            .map_err(words)?
            .reply()
            .map_err(words)?;
        let mut desk = Self {
            line,
            root,
            places: vec![],
            keys: HashMap::new(),
            spare: None,
            per_key: 0,
            clipboard: Clipboard::new().ok(),
            shape: None,
            held_shift: false,
        };
        desk.read_keys()?;
        Ok(desk)
    }

    fn read_keys(&mut self) -> Result<()> {
        let setup = self.line.setup();
        let (first, last) = (setup.min_keycode, setup.max_keycode);
        let map = self.line.get_keyboard_mapping(first, last - first + 1);
        let map = map.map_err(words)?.reply().map_err(words)?;
        self.per_key = map.keysyms_per_keycode;
        let per = usize::from(map.keysyms_per_keycode).max(1);
        for (i, signs) in map.keysyms.chunks(per).enumerate() {
            let key = first + i as u8;
            if signs.iter().all(|sign| *sign == 0) {
                self.spare = Some(key);
            }
            // Without and with shift. The rest needs keys that not everybody has.
            for (level, sign) in signs.iter().take(2).enumerate() {
                if *sign != 0 {
                    self.keys.entry(*sign).or_insert((key, level == 1));
                }
            }
            // A key with only a small letter has the large one as well.
            if let [small, 0, ..] = signs
                && (0x61..=0x7a).contains(small)
            {
                self.keys.entry(small - 0x20).or_insert((key, true));
            }
        }
        Ok(())
    }

    fn press(&self, key: u8, down: bool) -> Result<()> {
        let what = if down {
            KEY_PRESS_EVENT
        } else {
            KEY_RELEASE_EVENT
        };
        let sent = self.line.xtest_fake_input(what, key, 0, self.root, 0, 0, 0);
        sent.map_err(words)?.check().map_err(words)
    }

    /// Puts a sign on the spare key, if no key has it.
    fn key_for(&mut self, sign: u32) -> Result<Option<(u8, bool)>> {
        if let Some(found) = self.keys.get(&sign) {
            return Ok(Some(*found));
        }
        let Some(spare) = self.spare else {
            return Ok(None);
        };
        let signs = vec![sign; usize::from(self.per_key)];
        let set = self
            .line
            .change_keyboard_mapping(1, spare, self.per_key, &signs);
        set.map_err(words)?.check().map_err(words)?;
        self.line.sync().map_err(words)?;
        // Programs have to hear of it before the key comes.
        std::thread::sleep(Duration::from_millis(12));
        Ok(Some((spare, false)))
    }

    /// Presses a sign and lets go of it.
    fn tap(&mut self, sign: u32) -> Result<()> {
        let Some((key, needs_shift)) = self.key_for(sign)? else {
            return Ok(());
        };
        let shift = self.keys.get(&SHIFT).map(|(key, _)| *key);
        let shift = shift.filter(|_| needs_shift && !self.held_shift);
        if let Some(shift) = shift {
            self.press(shift, true)?;
        }
        self.press(key, true)?;
        self.press(key, false)?;
        match shift {
            Some(shift) => self.press(shift, false),
            None => Ok(()),
        }
    }

    fn button(&self, button: u8, down: bool) -> Result<()> {
        let what = match down {
            true => BUTTON_PRESS_EVENT,
            false => BUTTON_RELEASE_EVENT,
        };
        let sent = self
            .line
            .xtest_fake_input(what, button, 0, self.root, 0, 0, 0);
        sent.map_err(words)?.check().map_err(words)
    }
}

/// The number that a sign has in X11.
fn sign_of(c: char) -> u32 {
    match u32::from(c) {
        code @ (0x20..=0x7e | 0xa0..=0xff) => code,
        0x0a | 0x0d => 0xff0d,
        0x09 => 0xff09,
        code => UNICODE | code,
    }
}

/// The same for what a browser calls a key.
fn sign_for(key: &str) -> Option<u32> {
    let mut signs = key.chars();
    if let (Some(one), None) = (signs.next(), signs.next()) {
        return Some(sign_of(one));
    }
    Some(match key {
        "Enter" => 0xff0d,
        "Tab" => 0xff09,
        "Backspace" => 0xff08,
        "Escape" => 0xff1b,
        "Delete" => 0xffff,
        "Insert" => 0xff63,
        "ArrowLeft" => 0xff51,
        "ArrowUp" => 0xff52,
        "ArrowRight" => 0xff53,
        "ArrowDown" => 0xff54,
        "Home" => 0xff50,
        "End" => 0xff57,
        "PageUp" => 0xff55,
        "PageDown" => 0xff56,
        "Shift" => SHIFT,
        "Control" => 0xffe3,
        "Alt" => 0xffe9,
        "Meta" => 0xffeb,
        "AltGraph" => 0xfe03,
        "CapsLock" => 0xffe5,
        "ContextMenu" => 0xff67,
        "PrintScreen" => 0xff61,
        "Pause" => 0xff13,
        key => {
            let number: u32 = key.strip_prefix('F')?.parse().ok()?;
            (1..=12).contains(&number).then_some(0xffbd + number)?
        }
    })
}

impl Screen for Desk {
    fn monitors(&mut self) -> Result<Vec<Monitor>> {
        let found = self.line.randr_get_monitors(self.root, true);
        let found = found.map_err(words)?.reply().map_err(words)?;
        self.places.clear();
        let mut out = Vec::new();
        for (i, one) in found.monitors.iter().enumerate() {
            let name = self.line.get_atom_name(one.name).map_err(words)?;
            let name = name.reply().map(|name| name.name).unwrap_or_default();
            let name = nbk_link::words::tidy(&String::from_utf8_lossy(&name));
            self.places.push(Place {
                x: one.x,
                y: one.y,
                w: one.width,
                h: one.height,
            });
            out.push(Monitor {
                name: if name.is_empty() {
                    format!("Screen {}", i + 1)
                } else {
                    name
                },
                width: one.width.into(),
                height: one.height.into(),
            });
        }
        if out.is_empty() {
            let all = self.line.get_geometry(self.root).map_err(words)?;
            let all = all.reply().map_err(words)?;
            self.places.push(Place {
                x: 0,
                y: 0,
                w: all.width,
                h: all.height,
            });
            out.push(Monitor {
                name: "Screen".into(),
                width: all.width.into(),
                height: all.height.into(),
            });
        }
        Ok(out)
    }

    fn picture(&mut self, monitor: usize) -> Result<Picture> {
        let place = self.places.get(monitor).ok_or("that screen is gone")?;
        let (width, height) = (usize::from(place.w), usize::from(place.h));
        let got = self.line.get_image(
            ImageFormat::Z_PIXMAP,
            self.root,
            place.x,
            place.y,
            place.w,
            place.h,
            !0,
        );
        let got = got.map_err(words)?.reply().map_err(words)?;
        if got.data.len() != width * height * 4 {
            return Err("this desktop has fewer colors than can be shown here".into());
        }
        let big = self.line.setup().image_byte_order == ImageOrder::MSB_FIRST;
        let dots = got.data.chunks_exact(4).map(|dot| {
            let dot = [dot[0], dot[1], dot[2], dot[3]];
            let dot = if big {
                u32::from_be_bytes(dot)
            } else {
                u32::from_le_bytes(dot)
            };
            dot & 0xff_ffff
        });
        Ok(Picture {
            width,
            height,
            dots: dots.collect(),
        })
    }

    fn pointer(&mut self, monitor: usize) -> Option<(i32, i32)> {
        let place = self.places.get(monitor)?;
        let at = self.line.query_pointer(self.root).ok()?.reply().ok()?;
        let (x, y) = (at.root_x - place.x, at.root_y - place.y);
        let inside = x >= 0 && y >= 0 && (x as u16) < place.w && (y as u16) < place.h;
        inside.then_some((x.into(), y.into()))
    }

    fn shape(&mut self) -> Option<Option<Shape>> {
        let now = self.line.xfixes_get_cursor_image().ok()?.reply().ok()?;
        if self.shape == Some(now.cursor_serial) {
            return None;
        }
        self.shape = Some(now.cursor_serial);
        let (w, h) = (now.width, now.height);
        // The colors are mixed with how much can be seen of them already.
        let dots = now.cursor_image.iter().flat_map(|dot| {
            let [a, r, g, b] = dot.to_be_bytes();
            let whole = |part: u8| match a {
                0 => 0,
                a => (u32::from(part) * 255 / u32::from(a)).min(255) as u8,
            };
            [whole(r), whole(g), whole(b), a]
        });
        let dots: Vec<u8> = dots.collect();
        let seen = dots.chunks_exact(4).any(|dot| dot[3] > 0);
        let fits =
            seen && w <= 128 && h <= 128 && dots.len() == usize::from(w) * usize::from(h) * 4;
        Some(fits.then(|| {
            let png = png(&dots, w.into(), h.into(), ::png::ColorType::Rgba);
            Shape {
                w: w.into(),
                h: h.into(),
                x: now.xhot.into(),
                y: now.yhot.into(),
                png: base64::engine::general_purpose::STANDARD.encode(png),
            }
        }))
    }

    fn act(&mut self, monitor: usize, act: &Act) -> Result<()> {
        match act {
            Act::Move(x, y) => {
                let place = self.places.get(monitor).ok_or("that screen is gone")?;
                let x = (*x).clamp(0, i32::from(place.w) - 1) as i16 + place.x;
                let y = (*y).clamp(0, i32::from(place.h) - 1) as i16 + place.y;
                let what = MOTION_NOTIFY_EVENT;
                let sent = self.line.xtest_fake_input(what, 0, 0, self.root, x, y, 0);
                sent.map_err(words)?.check().map_err(words)
            }
            Act::Button(button, down) => {
                let button = match button {
                    Button::Left => 1,
                    Button::Middle => 2,
                    Button::Right => 3,
                };
                self.button(button, *down)
            }
            Act::Wheel(x, y) => {
                let turns = |button: u8, times: i32| {
                    (0..times).try_for_each(|_| {
                        self.button(button, true)?;
                        self.button(button, false)
                    })
                };
                turns(if *y < 0 { 4 } else { 5 }, y.abs())?;
                turns(if *x < 0 { 6 } else { 7 }, x.abs())
            }
            Act::Key(key, down) => {
                let Some(sign) = sign_for(key) else {
                    return Ok(());
                };
                if sign == SHIFT {
                    self.held_shift = *down;
                }
                let Some((code, needs_shift)) = self.key_for(sign)? else {
                    return Ok(());
                };
                // They mean the sign. On their keyboard it can take shift where it does
                // not here, or the other way round.
                let shift = self.keys.get(&SHIFT).map(|(code, _)| *code);
                let is_sign = key.chars().count() == 1 && key != " ";
                let other = *down && is_sign && needs_shift != self.held_shift;
                let Some(shift) = shift.filter(|_| other) else {
                    return self.press(code, *down);
                };
                self.press(shift, needs_shift)?;
                self.press(code, true)?;
                self.press(shift, self.held_shift)
            }
            Act::Text(text) => text.chars().try_for_each(|c| self.tap(sign_of(c))),
        }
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

impl Drop for Desk {
    fn drop(&mut self) {
        // The spare key is nobody's again.
        if let Some(spare) = self.spare {
            let none = vec![0; usize::from(self.per_key)];
            let _ = self
                .line
                .change_keyboard_mapping(1, spare, self.per_key, &none);
            let _ = self.line.sync();
        }
    }
}

/// How large the bar is, and the letters in it.
const HIGH: u16 = 34;
const LARGER: usize = 2;
const END: &str = "End it";
/// How often it is put on top of everything again.
const ON_TOP: Duration = Duration::from_millis(500);

const SHOWN: u8 = 0;
const ENDED: u8 = 1;
const BROKEN: u8 = 2;

/// The bar at the top of the screen. It belongs to no window manager, so nothing hides
/// it, moves it away or closes it.
pub(super) struct Line {
    state: Arc<AtomicU8>,
    gone: Arc<AtomicBool>,
}

/// Letters as dots. What this font does not have is a box.
fn letters(text: &str, ink: u32, ground: u32) -> Picture {
    let signs: Vec<[u8; 8]> = text
        .chars()
        .map(|c| {
            let found = font8x8::BASIC_FONTS.get(c);
            let found = found.or_else(|| font8x8::LATIN_FONTS.get(c));
            found.unwrap_or([0, 126, 66, 66, 66, 66, 126, 0])
        })
        .collect();
    let (width, height) = (signs.len() * 8 * LARGER, 8 * LARGER);
    let mut dots = vec![ground; width * height];
    for (i, sign) in signs.iter().enumerate() {
        for y in 0..height {
            for x in 0..8 * LARGER {
                if sign[y / LARGER] >> (x / LARGER) & 1 == 1 {
                    dots[y * width + i * 8 * LARGER + x] = ink;
                }
            }
        }
    }
    Picture {
        width,
        height,
        dots,
    }
}

impl Line {
    pub(super) fn show(text: &str, row: usize) -> Result<Self> {
        let (line, root) = connect()?;
        let screen = line.setup().roots.iter().find(|one| one.root == root);
        let screen = screen.ok_or("this computer has no screen")?;
        let (all, depth, wide) = (screen.width_in_pixels, screen.root_depth, 16_u16);
        let text = letters(text, 0xff_ffff, 0xb4_2318);
        let end = letters(END, 0xb4_2318, 0xff_ffff);
        let button = end.width as u16 + 2 * wide;
        let width = (text.width as u16 + button + 3 * wide).min(all);
        let window = line.generate_id().map_err(words)?;
        let how = CreateWindowAux::new()
            .background_pixel(0xb4_2318)
            .override_redirect(1)
            .event_mask(EventMask::BUTTON_PRESS | EventMask::EXPOSURE);
        let made = line.create_window(
            depth,
            window,
            root,
            ((all - width) / 2) as i16,
            (row * usize::from(HIGH + 2)).min(usize::from(screen.height_in_pixels - HIGH)) as i16,
            width,
            HIGH,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &how,
        );
        made.map_err(words)?.check().map_err(words)?;
        let ink = line.generate_id().map_err(words)?;
        let made = line.create_gc(ink, window, &CreateGCAux::new().foreground(0xff_ffff));
        made.map_err(words)?.check().map_err(words)?;
        line.map_window(window)
            .map_err(words)?
            .check()
            .map_err(words)?;

        let (state, gone) = (
            Arc::new(AtomicU8::new(SHOWN)),
            Arc::new(AtomicBool::new(false)),
        );
        let it = Self {
            state: state.clone(),
            gone: gone.clone(),
        };
        std::thread::spawn(move || {
            let from = (width - button) as i16;
            let put = |picture: &Picture, x: i16| {
                let y = (HIGH as i16 - picture.height as i16) / 2;
                let bytes: Vec<u8> = picture
                    .dots
                    .iter()
                    .flat_map(|dot| dot.to_le_bytes())
                    .collect();
                let (w, h) = (picture.width as u16, picture.height as u16);
                let format = ImageFormat::Z_PIXMAP;
                line.put_image(format, window, ink, w, h, x, y, 0, depth, &bytes)
            };
            let draw = || -> Result<(), x11rb::errors::ConnectionError> {
                put(&text, wide as i16)?;
                let ground = Rectangle {
                    x: from,
                    y: 4,
                    width: button - 4,
                    height: HIGH - 8,
                };
                line.poly_fill_rectangle(window, ink, &[ground])?;
                put(&end, from + wide as i16 - 2)?;
                line.flush()
            };
            let mut last = Instant::now();
            let _ = draw();
            while !gone.load(Ordering::Relaxed) {
                match line.poll_for_event() {
                    Ok(Some(Event::ButtonPress(press))) if press.event_x >= from => {
                        state.store(ENDED, Ordering::Relaxed);
                    }
                    Ok(Some(Event::Expose(_))) => drop(draw()),
                    Ok(Some(_)) => {}
                    Ok(None) => std::thread::sleep(Duration::from_millis(40)),
                    Err(_) => {
                        state.store(BROKEN, Ordering::Relaxed);
                        return;
                    }
                }
                if last.elapsed() > ON_TOP {
                    last = Instant::now();
                    let up = ConfigureWindowAux::new().stack_mode(StackMode::ABOVE);
                    let raised = line.configure_window(window, &up).map(drop);
                    let raised = raised.and_then(|()| line.map_window(window).map(drop));
                    if raised.and_then(|()| line.flush()).is_err() {
                        state.store(BROKEN, Ordering::Relaxed);
                        return;
                    }
                }
            }
            let _ = line.destroy_window(window);
            let _ = line.sync();
        });
        Ok(it)
    }
}

impl Bar for Line {
    fn ended(&mut self) -> Result<bool> {
        match self.state.load(Ordering::Relaxed) {
            SHOWN => Ok(false),
            ENDED => Ok(true),
            _ => Err("whoever sits at that computer could not see any more that you look".into()),
        }
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        self.gone.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Child, Command};

    struct Runs(Child);

    impl Drop for Runs {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[track_caller]
    fn soon(mut fine: impl FnMut() -> bool) {
        let since = Instant::now();
        while !fine() {
            assert!(
                since.elapsed() < Duration::from_secs(20),
                "it never happened"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Run it like this, where nobody sits:
    /// `xvfb-run -s '-screen 0 1280x800x24' cargo test -p nbk-worker x11 -- --ignored`
    #[test]
    #[ignore = "needs a desktop with X11, xterm and xclip that is nobody's"]
    fn a_real_desktop_is_seen_and_used() {
        let folder = tempfile::tempdir().unwrap();
        let typed = folder.path().join("typed");
        let script = format!(
            "IFS= read -r x; printf %s \"$x\" > {}; sleep 60",
            typed.display()
        );
        let mut desk = Desk::open().unwrap();
        let all = desk.monitors().unwrap();
        assert_eq!((all[0].width, all[0].height), (1280, 800));
        let empty = desk.picture(0).unwrap();
        let _xterm = Runs(
            Command::new("xterm")
                .args([
                    "-geometry",
                    "80x20+100+200",
                    "-u8",
                    "-e",
                    "sh",
                    "-c",
                    &script,
                ])
                .env("LC_ALL", "C.UTF-8")
                .spawn()
                .unwrap(),
        );
        soon(|| desk.picture(0).unwrap() != empty);
        std::thread::sleep(Duration::from_millis(500));

        // The mouse goes there, and everything that is typed arrives, also signs that
        // this keyboard has no key for.
        desk.act(0, &Act::Move(300, 320)).unwrap();
        assert_eq!(desk.pointer(0), Some((300, 320)));
        soon(|| matches!(desk.shape(), Some(Some(_))));
        assert_eq!(desk.shape(), None);
        for down in [true, false] {
            desk.act(0, &Act::Button(Button::Left, down)).unwrap();
        }
        desk.act(0, &Act::Text("Tide: 6 m, grün € 日本 ~|\\".into()))
            .unwrap();
        // With shift and without, and the same signs from a keyboard that is laid out in
        // another way: shift is held where it is not needed, and is not where it is.
        for (shift, key) in [
            (true, "A"),
            (false, "B"),
            (false, "\""),
            (true, "/"),
            (true, "ü"),
        ] {
            desk.act(0, &Act::Key("Shift".into(), shift)).unwrap();
            for down in [true, false] {
                desk.act(0, &Act::Key(key.into(), down)).unwrap();
            }
        }
        desk.act(0, &Act::Key("Shift".into(), false)).unwrap();
        for down in [true, false] {
            desk.act(0, &Act::Key("Enter".into(), down)).unwrap();
        }
        soon(|| typed.exists());
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(
            std::fs::read_to_string(&typed).unwrap(),
            "Tide: 6 m, grün € 日本 ~|\\AB\"/ü"
        );
        // A terminal hides the pointer while somebody types.
        assert_eq!(desk.shape(), Some(None));
        // Nothing here ends anything.
        desk.act(0, &Act::Move(i32::MIN, i32::MAX)).unwrap();
        desk.act(0, &Act::Wheel(3, -3)).unwrap();
        desk.act(0, &Act::Key("Unidentified".into(), true)).unwrap();

        // The clipboard, both ways, with another program.
        desk.copy("from far away").unwrap();
        let read = Command::new("xclip")
            .args(["-o", "-selection", "clipboard"])
            .output();
        assert_eq!(read.unwrap().stdout, b"from far away");
        let write = "printf 'from here' | xclip -selection clipboard >/dev/null 2>&1";
        assert!(
            Command::new("sh")
                .args(["-c", write])
                .status()
                .unwrap()
                .success()
        );
        soon(|| desk.copied().as_deref() == Some("from here"));

        // The bar is above everything, and its button ends it.
        let mut bar = Line::show("Sam controls this screen, over node.black", 0).unwrap();
        // Somebody else who looks has one below it, and neither is ever empty.
        let other = Line::show("Lee sees this screen, over node.black", 1).unwrap();
        std::thread::sleep(ON_TOP * 2);
        for _ in 0..20 {
            let now = desk.picture(0).unwrap();
            for top in [0, usize::from(HIGH) + 2] {
                let row = |y: usize| &now.dots[(top + y) * 1280..][..1280];
                let ink = (9..25).flat_map(row).filter(|dot| **dot == 0xff_ffff);
                assert!(ink.count() > 500, "the bar at {top} says nothing");
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        drop(other);
        let red = |desk: &mut Desk| desk.picture(0).unwrap().dots[640 + 3 * 1280] == 0xb4_2318;
        soon(|| red(&mut desk));
        let _cover = Runs(
            Command::new("xterm")
                .args(["-fullscreen", "-e", "sleep", "60"])
                .spawn()
                .unwrap(),
        );
        std::thread::sleep(Duration::from_secs(1));
        soon(|| red(&mut desk));
        assert!(!bar.ended().unwrap());
        let picture = desk.picture(0).unwrap();
        // The button is at the end of it.
        let end = (0..1280)
            .rev()
            .find(|x| picture.dots[8 * 1280 + x] == 0xb4_2318);
        desk.act(0, &Act::Move(end.unwrap() as i32 - 30, 17))
            .unwrap();
        for down in [true, false] {
            desk.act(0, &Act::Button(Button::Left, down)).unwrap();
        }
        soon(|| bar.ended().unwrap());
        drop(bar);
        soon(|| !red(&mut desk));
    }

    #[test]
    fn keys_have_the_numbers_that_x11_gives_them() {
        let all = ["a", "A", " ", "ü", "€", "日", "Enter", "F1", "F12", "Shift"];
        let want = [
            0x61,
            0x41,
            0x20,
            0xfc,
            0x0100_20ac,
            0x0100_65e5,
            0xff0d,
            0xffbe,
            0xffc9,
            0xffe1,
        ];
        assert_eq!(all.map(|key| sign_for(key).unwrap()), want);
        for not in ["", "F13", "F0", "Dead", "Unidentified", "Fn"] {
            assert_eq!(sign_for(not), None, "{not:?}");
        }
    }
}
