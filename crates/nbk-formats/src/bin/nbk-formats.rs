//! Reads one file in a process of its own. The `nbk` program has this inside
//! it. This small one is for trying things by hand, and for the tests:
//!
//! ```text
//! nbk-formats '{"mail":{}}' < letter.eml
//! ```

fn main() {
    nbk_formats::apart::serve_if_asked();
    let question = std::env::args().nth(1);
    let answer = question.map(|q| nbk_formats::apart::answer_by_hand(&q));
    match answer {
        Some(Ok(text)) => println!("{text}"),
        Some(Err(why)) => {
            eprintln!("{why}");
            std::process::exit(1);
        }
        None => {
            eprintln!("usage: nbk-formats '{{\"mail\":{{}}}}' < letter.eml");
            std::process::exit(2);
        }
    }
}
