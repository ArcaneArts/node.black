//! Says what of some workflows would not happen here:
//! `cargo run -p nbk-workflow --example notes -- .github/workflows/*.yml`

fn main() {
    for file in std::env::args().skip(1) {
        let text = std::fs::read_to_string(&file).expect("a file");
        match nbk_workflow::workflow(&text) {
            Err(broken) => println!("{file}: cannot be read, {broken}"),
            Ok(it) => {
                println!("{file}: {} jobs, {} notes", it.jobs.len(), it.notes.len());
                for note in it.notes {
                    let how = if note.stops { "STOPS" } else { "differs" };
                    let job = note.job.map(|job| format!(" ({job})")).unwrap_or_default();
                    println!("  {how} line {}{job}: {}", note.line, note.text);
                }
            }
        }
    }
}
