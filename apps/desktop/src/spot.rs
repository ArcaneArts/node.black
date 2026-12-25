//! Where the window of the tray opens: right at its icon, and whole on the screen.

/// How far it stays away from the edges.
const AWAY: f64 = 8.0;

/// A part of the desktop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    /// The left edge.
    pub x: f64,
    /// The upper edge.
    pub y: f64,
    /// How wide.
    pub width: f64,
    /// How high.
    pub height: f64,
}

/// One screen, in its own pixels, the way Tauri tells it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    /// All of it.
    pub whole: Area,
    /// Without the menu bar, the Dock and the taskbar.
    pub free: Area,
    /// How many pixels make a point.
    pub scale: f64,
}

impl Area {
    fn over(self, by: f64) -> Self {
        Self {
            x: self.x / by,
            y: self.y / by,
            width: self.width / by,
            height: self.height / by,
        }
    }
    fn middle(self) -> (f64, f64) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }
    fn has(self, (x, y): (f64, f64)) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }
}

/// The upper left corner for a window of this size in points. `icon` is in pixels too, and missing
/// where a system does not say it.
///
/// With `points`, screens stand side by side in points, as on a Mac, and the answer is in points.
/// Every number about a screen is then in pixels of that screen, so two of them cannot be compared
/// before that is taken out. Otherwise it is all in pixels.
pub fn spot(
    icon: Option<Area>,
    size: (f64, f64),
    screens: &[Screen],
    points: bool,
) -> Option<(f64, f64)> {
    let by = |screen: &Screen| if points { screen.scale } else { 1.0 };
    let on = |screen: &&Screen| {
        icon.is_some_and(|icon| {
            screen
                .whole
                .over(by(screen))
                .has(icon.over(by(screen)).middle())
        })
    };
    let found = screens.iter().find(on);
    let screen = found.or_else(|| screens.first())?;
    let icon = icon
        .filter(|_| found.is_some())
        .map(|icon| icon.over(by(screen)).middle());

    let free = screen.free.over(by(screen));
    let per = if points { 1.0 } else { screen.scale };
    let (width, height, away) = (size.0 * per, size.1 * per, AWAY * per);
    let (x, y) = match icon {
        // The bar is at the bottom, or beside.
        Some((x, y)) if y > free.y + free.height / 2.0 => {
            (x - width / 2.0, free.y + free.height - height - away)
        }
        Some((x, _)) => (x - width / 2.0, free.y + away / 2.0),
        None => (free.x + free.width - width - away, free.y + away),
    };
    let right = (free.x + free.width - width - away).max(free.x + away);
    Some((x.clamp(free.x + away, right), y))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (f64, f64) = (340.0, 400.0);

    fn area(x: f64, y: f64, width: f64, height: f64) -> Area {
        Area {
            x,
            y,
            width,
            height,
        }
    }

    /// A sharp built-in screen, with an ordinary one to the right of it.
    fn mac() -> [Screen; 2] {
        [
            Screen {
                whole: area(0.0, 0.0, 3024.0, 1964.0),
                free: area(0.0, 74.0, 3024.0, 1890.0),
                scale: 2.0,
            },
            Screen {
                whole: area(1512.0, 0.0, 1920.0, 1080.0),
                free: area(1512.0, 25.0, 1920.0, 1055.0),
                scale: 1.0,
            },
        ]
    }

    #[test]
    fn under_the_icon_of_a_mac() {
        // 40 points wide, in the middle of the bar.
        let icon = area(1400.0, 0.0, 80.0, 74.0);
        assert_eq!(
            spot(Some(icon), SIZE, &mac(), true),
            Some((720.0 - 170.0, 41.0))
        );
    }

    #[test]
    fn on_the_screen_where_it_was_pressed() {
        let icon = area(2500.0, 0.0, 40.0, 25.0);
        // Taken as pixels of the first screen, this would be on the first screen.
        let there = spot(Some(icon), SIZE, &[mac()[1], mac()[0]], true);
        assert_eq!(there, Some((2520.0 - 170.0, 29.0)));
    }

    #[test]
    fn never_over_the_edge() {
        let icon = area(2980.0, 0.0, 44.0, 74.0);
        assert_eq!(
            spot(Some(icon), SIZE, &mac(), true),
            Some((1512.0 - 340.0 - 8.0, 41.0))
        );
    }

    #[test]
    fn above_the_bar_of_windows() {
        let screen = Screen {
            whole: area(0.0, 0.0, 2560.0, 1440.0),
            free: area(0.0, 0.0, 2560.0, 1368.0),
            scale: 1.5,
        };
        let icon = area(2300.0, 1380.0, 48.0, 48.0);
        let (x, y) = spot(Some(icon), SIZE, &[screen], false).unwrap();
        assert_eq!((x, y), (2560.0 - 510.0 - 12.0, 1368.0 - 600.0 - 12.0));
    }

    #[test]
    fn in_the_corner_if_nobody_says_where_the_icon_is() {
        assert_eq!(
            spot(None, SIZE, &mac(), true),
            Some((1512.0 - 340.0 - 8.0, 45.0))
        );
        assert_eq!(spot(None, SIZE, &[], true), None);
    }
}
