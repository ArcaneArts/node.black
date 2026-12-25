//! The test every driver has to pass on the real core: the real tree, with the
//! real store on a disk.
//!
//! [`nbk_driver_test`] plays the part of the core and looks at a driver from
//! inside. This is the other half. It makes a node of each kind and lives its life
//! with four people, one of each level and one with none, and asks the tree
//! whether everything it promises is true for this driver: that nobody can do more
//! than their level, that a change can be taken back and put back, that everybody
//! reads the same, that it is all there after a restart, and that nothing goes
//! wrong with nobody looking.
//!
//! It lives twice: once with the least that each action needs, and once with one
//! person who does everything, because some of it belongs to whoever began it.
//!
//! Both halves take the same [`Sample`]s:
//!
//! ```no_run
//! # use std::sync::Arc;
//! # async fn test(driver: Arc<dyn nbk_driver::Driver>, samples: Vec<nbk_tree_test::Sample>) {
//! assert_eq!(nbk_tree_test::problems(driver, samples).await, [""; 0]);
//! # }
//! ```

mod life;
mod stage;

pub use nbk_driver_test::Sample;

use life::By;
use nbk_driver::Driver;
use std::sync::Arc;

/// Everything that goes wrong with a driver, in words. Empty means it passes.
/// Needs a runtime with several threads.
pub async fn problems(driver: Arc<dyn Driver>, samples: Vec<Sample>) -> Vec<String> {
    let mut out = Vec::new();
    for sample in samples {
        for by in [By::One, By::Each] {
            for wrong in life::live(driver.clone(), sample.clone(), by).await {
                let wrong = format!("{}: {wrong}", sample.kind);
                if !out.contains(&wrong) {
                    out.push(wrong);
                }
            }
        }
    }
    out
}
