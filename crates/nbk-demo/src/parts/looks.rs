//! A few things that somebody gave a color, an emoji or a picture. Only a few: if
//! everything had one, nothing would stand out.

use crate::make::art::Scene;
use crate::script::Script;
use nbk_driver::json;

/// A rowing boat in the evening. It is small, so there is nothing else in it.
const BOAT: Scene = Scene {
    seed: 12,
    sky: 2,
    sun: (0.7, 0.36),
    fog: 0.1,
    boats: &[(0.42, 0.95, false)],
    jetty: false,
};

pub fn write(s: &mut Script) {
    let teal = json!({ "hue": 180, "saturation": 100 });
    let orange = json!({ "hue": 48, "saturation": 90 });
    let look = json!({ "ref": "/workshop", "color": teal });
    s.run(s.at(-58, 9, 20), "lee", "customize", look);
    let look = json!({ "ref": "/launch", "color": orange, "emoji": "⛵" });
    s.run(s.at(-29, 9, 40), "mika", "customize", look);
    let square = BOAT.paint(192).middle().jpeg();
    s.picture(s.at(-27, 16, 5), "sam", "/booking", square);
}
