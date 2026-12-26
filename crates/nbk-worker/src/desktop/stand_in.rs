//! A screen that is made up, for tests and for trying the app without anybody's real
//! one. It has a window that can be scrolled and typed into, and says what was done.
//! Not in a build that people get.

use super::{Act, Bar, May, Picture, Screen, Screens};
use crate::Result;
use nbk_link::screen::{Monitor, Shape};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Everything that is known about it, for a test to look at and to change.
#[derive(Debug, Default)]
pub struct State {
    /// What was done, in order.
    pub acts: Vec<Act>,
    /// What was typed.
    pub text: String,
    /// The clipboard.
    pub clipboard: Option<String>,
    /// Whether some other program has it open right now, so that nobody can read it.
    pub busy: bool,
    /// What the system does not allow yet. Then it can only be looked at.
    pub lacks: Option<String>,
    /// Whether somebody pressed the button of the bar.
    pub ended: bool,
    /// What each bar that is there right now says.
    pub bars: Vec<String>,
    /// How far down each bar was that there ever was.
    pub rows: Vec<usize>,
    pointer: (i32, i32),
    scrolled: i32,
}

/// Two screens that are made up.
#[derive(Debug, Clone, Default)]
pub struct StandIn(pub Arc<Mutex<State>>);

const SIZES: [(usize, usize); 2] = [(1280, 800), (800, 600)];

impl StandIn {
    /// What is known about it.
    pub fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

struct Shown(StandIn, String);

impl Screens for StandIn {
    fn open(&self) -> Result<Box<dyn Screen>> {
        Ok(Box::new(self.clone()))
    }

    fn bar(&self, text: &str, row: usize) -> Result<Box<dyn Bar>> {
        let mut state = self.state();
        state.bars.push(text.to_owned());
        state.rows.push(row);
        drop(state);
        Ok(Box::new(Shown(self.clone(), text.to_owned())))
    }
}

impl Bar for Shown {
    fn ended(&mut self) -> Result<bool> {
        Ok(self.0.state().ended)
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        let mut state = self.0.state();
        let at = state.bars.iter().position(|bar| *bar == self.1);
        at.map(|at| state.bars.remove(at));
    }
}

/// Lines that look like letters, so that there is something to see.
fn write(picture: &mut Picture, text: &str, (left, top): (usize, usize), ink: u32) {
    use font8x8::UnicodeFonts as _;
    for (i, c) in text.chars().enumerate() {
        let sign = font8x8::BASIC_FONTS.get(c).unwrap_or_default();
        for y in 0..16 {
            for x in 0..16 {
                let (at_x, at_y) = (left + i * 16 + x, top + y);
                if sign[y / 2] >> (x / 2) & 1 == 1 && at_x < picture.width && at_y < picture.height
                {
                    picture.dots[at_y * picture.width + at_x] = ink;
                }
            }
        }
    }
}

impl Screen for StandIn {
    fn may(&mut self, _: bool) -> May {
        let lacks = self.state().lacks.clone();
        May {
            act: lacks.is_none(),
            lacks,
        }
    }

    fn monitors(&mut self) -> Result<Vec<Monitor>> {
        let one = |(name, (width, height)): (&str, (usize, usize))| Monitor {
            name: name.into(),
            width: width as u32,
            height: height as u32,
        };
        Ok(["Large", "Small"].into_iter().zip(SIZES).map(one).collect())
    }

    fn picture(&mut self, monitor: usize) -> Result<Picture> {
        let state = self.state();
        let (width, height) = SIZES[monitor];
        let ground = [0x2f_5d_8a, 0x3d_6b_4f][monitor];
        let mut picture = Picture {
            width,
            height,
            dots: vec![ground; width * height],
        };
        let (left, top, right, bottom) = (80, 70, width - 80, height - 60);
        for y in top..bottom {
            let paper = if y < top + 34 { 0xe4_e4_e8 } else { 0xff_ff_ff };
            picture.dots[y * width + left..y * width + right].fill(paper);
        }
        write(&mut picture, "Harbor log", (left + 16, top + 9), 0x33_33_38);
        for line in 0..(bottom - top - 100) / 26 {
            let number = line as i32 + state.scrolled;
            let text = format!("{number:>4}  tide {}", (number * 7919).rem_euclid(9973));
            write(
                &mut picture,
                &text,
                (left + 16, top + 50 + line * 26),
                0x22_22_26,
            );
        }
        write(
            &mut picture,
            &format!("> {}_", state.text),
            (left + 16, bottom - 34),
            0x0a_6a_4a,
        );
        Ok(picture)
    }

    fn pointer(&mut self, _: usize) -> Option<(i32, i32)> {
        Some(self.state().pointer)
    }

    fn shape(&mut self) -> Option<Option<Shape>> {
        None
    }

    fn act(&mut self, _: usize, act: &Act) -> Result<()> {
        let mut state = self.state();
        match act {
            Act::Move(x, y) => state.pointer = (*x, *y),
            Act::Wheel(_, y) => state.scrolled += y,
            Act::Text(text) => state.text.push_str(text),
            Act::Key(key, true) if key == "Backspace" => drop(state.text.pop()),
            Act::Key(key, true) if key == "Enter" => state.text.clear(),
            Act::Key(key, true) if key.chars().count() == 1 => state.text.push_str(key),
            _ => {}
        }
        state.acts.push(act.clone());
        Ok(())
    }

    fn copied(&mut self) -> Option<String> {
        let state = self.state();
        state.clipboard.clone().filter(|_| !state.busy)
    }

    fn copy(&mut self, text: &str) -> Result<()> {
        self.state().clipboard = Some(text.to_owned());
        Ok(())
    }
}
