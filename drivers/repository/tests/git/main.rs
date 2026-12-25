//! Everything here runs on real repositories, and is compared with what `git`
//! itself says about them.

mod bombs;
mod comparing;
mod failing;
mod importing;
#[cfg(unix)]
mod killing;
mod measuring;
mod merging;
mod reading;
mod searching;
#[cfg(unix)]
mod serving;
mod support;
mod writing;
