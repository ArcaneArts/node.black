//! A foghorn, for something to play.

use std::f32::consts::TAU;

/// How many times a second the sound is measured.
const RATE: u32 = 22_050;

/// Two low notes, as the horn on the breakwater gives them.
pub fn foghorn() -> Vec<u8> {
    let note = |t: f32, from: f32, long: f32, pitch: f32| {
        let t = t - from;
        if !(0.0..long + 0.6).contains(&t) {
            return 0.0;
        }
        let swell = (t / 0.18).min(1.0)
            * if t > long {
                (-(t - long) * 7.0).exp()
            } else {
                1.0
            };
        // Each overtone a little weaker, and the whole a little unsteady.
        let wobble = 1.0 + 0.004 * (t * 5.0 * TAU).sin();
        let tone = (1..=7).map(|n| {
            let n = n as f32;
            (t * pitch * n * wobble * TAU).sin() / n.powf(1.3)
        });
        tone.sum::<f32>() * swell * 0.3
    };
    let count = RATE * 9 / 2;
    let mut sound = Vec::with_capacity(count as usize * 2);
    for n in 0..count {
        let t = n as f32 / RATE as f32;
        let now = |t: f32| note(t, 0.1, 1.5, 110.0) + note(t, 2.2, 1.6, 82.4);
        // The hills answer.
        let all = now(t) + now(t - 0.34) * 0.22 + now(t - 0.61) * 0.12;
        let one = (all.clamp(-1.0, 1.0) * 30_000.0) as i16;
        sound.extend(one.to_le_bytes());
    }
    let mut out = b"RIFF".to_vec();
    out.extend((36 + sound.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16_u32.to_le_bytes());
    // Plain numbers, one channel.
    out.extend([1, 0, 1, 0]);
    out.extend(RATE.to_le_bytes());
    out.extend((RATE * 2).to_le_bytes());
    out.extend([2, 0, 16, 0]);
    out.extend(b"data");
    out.extend((sound.len() as u32).to_le_bytes());
    out.extend(sound);
    out
}
