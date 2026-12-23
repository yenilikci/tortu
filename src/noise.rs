//! Numbers that look random but are the same in every run, so that a file
//! always behaves the same.

use std::hash::{DefaultHasher, Hash, Hasher};

use crate::canvas::{mix, whole};

pub(crate) fn hash(value: &(impl Hash + ?Sized)) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// Turns a hash into a number from 0 to 1.
pub(crate) fn share(hash: u64) -> f32 {
    f32::from(u16::try_from(hash % 1000).unwrap_or_default()) / 1000.0
}

/// A curve between -1 and 1 that changes smoothly with `time`, and is
/// different for each `seed`.
pub(crate) fn wander(seed: u64, time: f32) -> f32 {
    let step = whole(time);
    let at = |step: u16| [share(hash(&(seed, step))) * 2.0 - 1.0; 3];
    let place = time.fract();
    let smooth = place * place * (3.0 - 2.0 * place);
    mix(at(step), at(step.wrapping_add(1)), smooth)[0]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wander_is_smooth_and_the_same_in_every_run() {
        let mut before = wander(7, 0.0);
        for step in 1..2000_u16 {
            let time = f32::from(step) * 0.05;
            let now = wander(7, time);
            assert!((-1.0..=1.0).contains(&now));
            assert!((now - before).abs() < 0.2, "a jump at {time}");
            assert!((now - wander(7, time)).abs() < f32::EPSILON);
            before = now;
        }
    }
}
