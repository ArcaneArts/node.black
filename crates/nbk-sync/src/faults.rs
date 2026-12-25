//! Places where a test can end the program or do something wrong on purpose.
//!
//! In a normal build these expand to nothing and `false`. The code behind them
//! is in `tests/`, which only exists while testing this crate. So there is no
//! setting, feature or variable that could switch one on.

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
