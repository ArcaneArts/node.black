//! Imports on a real tree. This program starts itself again to read a file, as
//! `nbk` does, so it has a `main` of its own that looks for that first.

mod google;
mod notion;
mod slack;
mod stage;
mod trello;

use std::pin::Pin;
use std::time::Instant;

type Test = fn() -> Pin<Box<dyn Future<Output = ()> + Send>>;

macro_rules! tests {
    ($($group:ident::$name:ident),* $(,)?) => {
        &[$((
            concat!(stringify!($group), "::", stringify!($name)),
            (|| Box::pin($group::$name())) as Test,
        )),*]
    };
}

const TESTS: &[(&str, Test)] = tests![
    slack::a_workspace_becomes_a_folder_of_channels,
    slack::what_was_closed_only_comes_to_whoever_asks,
    slack::a_shared_home_takes_nothing_that_was_closed,
    slack::nobody_is_told_and_nobody_is_taken_for_somebody,
    slack::it_goes_on_after_a_stop_and_after_a_crash,
    slack::one_step_takes_it_back,
    slack::access_and_quota_hold,
    slack::an_ai_brings_in_what_its_avatar_can,
    slack::a_key_with_less_has_imports_of_its_own,
    slack::broken_files_say_so,
    slack::odd_messages_cost_only_themselves,
    slack::a_large_workspace,
    trello::a_board_becomes_a_table,
    trello::it_goes_on_and_makes_nothing_twice,
    trello::words_from_outside_call_nobody,
    notion::pages_become_notes_and_databases_tables,
    notion::what_rows_lead_to_comes_along,
    notion::large_files_come_along,
    notion::it_goes_on_with_many_pages,
    notion::odd_exports_of_notion,
    google::each_service_becomes_what_it_was,
    google::photos_keep_their_day_and_their_albums,
    google::conversations_only_come_to_whoever_asks,
    google::in_any_language_and_with_a_hole,
    google::a_part_that_comes_later_counts,
    google::many_photos,
    google::a_large_mailbox_goes_on_where_it_stopped,
    google::many_letters,
    google::it_goes_on_with_many_files,
    google::odd_files_of_google_cost_only_themselves,
    notion::many_pages,
];

fn main() {
    nbk_formats::apart::serve_if_asked();
    let words: Vec<String> = std::env::args().skip(1).collect();
    if let [life, folder, user, connection, id] = &words[..]
        && life == stage::LIFE
    {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(stage::live(folder.as_ref(), user, connection, id));
        return;
    }
    let wanted = |name: &str| {
        let mut words = words
            .iter()
            .filter(|word| !word.starts_with('-'))
            .peekable();
        words.peek().is_none() || words.any(|word| name.contains(word.as_str()))
    };
    if words.iter().any(|word| word == "--list") {
        for (name, _) in TESTS {
            println!("{name}: test");
        }
        return;
    }
    let running: Vec<_> = TESTS
        .iter()
        .filter(|(name, _)| wanted(name))
        .map(|(name, test)| {
            let run = move || {
                let start = Instant::now();
                let runtime = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                    .unwrap();
                runtime.block_on(test());
                println!("{name} ... ok, {:.1} s", start.elapsed().as_secs_f32());
            };
            let thread = std::thread::Builder::new().name((*name).into());
            (name, thread.spawn(run).unwrap())
        })
        .collect();
    let failed: Vec<_> = running
        .into_iter()
        .filter_map(|(name, thread)| thread.join().is_err().then_some(*name))
        .collect();
    if !failed.is_empty() {
        println!("FAILED: {}", failed.join(", "));
        std::process::exit(1);
    }
}
