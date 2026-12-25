//! Cleans many pages at once, for `tools/browsers.ts`: a JSON list of pages on
//! standard input, and a list of [`Clean`](nbk_formats::html::Clean) back, with
//! `null` for a page that was given up.

use std::io::Read;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut asked = String::new();
    std::io::stdin().read_to_string(&mut asked)?;
    let pages: Vec<String> = serde_json::from_str(&asked)?;
    let one = |page: &String| nbk_formats::html::clean(page, 600).ok();
    let made: Vec<_> = pages.iter().map(one).collect();
    println!("{}", serde_json::to_string(&made)?);
    Ok(())
}
