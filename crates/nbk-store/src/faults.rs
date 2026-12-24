//! Places where a test can end the program, make a step fail, or use a store
//! that is broken on purpose.
//!
//! In a normal build these three expand to nothing, `()` and `false`. The code
//! behind them is in `tests/`, which only exists while testing this crate. So
//! there is no setting, feature or variable that could switch one on.

/// A step that can fail, such as a write. Goes just before the real thing.
#[cfg(test)]
macro_rules! step {
    ($name:literal) => {
        crate::tests::faults::step($name)?
    };
}
#[cfg(not(test))]
macro_rules! step {
    ($name:literal) => {};
}

/// Something is done, and the program could end right here.
#[cfg(test)]
macro_rules! passed {
    ($name:literal) => {
        crate::tests::faults::passed($name)
    };
}
#[cfg(not(test))]
macro_rules! passed {
    ($name:literal) => {};
}

/// Whether to do this wrong, to see if the tests notice.
#[cfg(test)]
macro_rules! broken {
    ($how:literal) => {
        crate::tests::faults::broken($how)
    };
}
#[cfg(not(test))]
macro_rules! broken {
    ($how:literal) => {
        false
    };
}
