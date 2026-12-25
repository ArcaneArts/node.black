//! Runs a script that somebody wrote, in an engine that has the language and
//! nothing else: no files, no network, no clock of its own and no other thread.
//! It is one question like the others here, so the process around it is closed
//! as well, and has a limit on time and memory.
//!
//! The first part of the bytes is a kit, which is ours. It has to define `kit`
//! with `begin(text)`, `turn()` and `end()`. The rest is the text for `begin`,
//! which holds what the stranger wrote.

use crate::{Error, Result};

/// Turns a script may take.
#[cfg(feature = "script")]
const TURNS: usize = 100_000;
/// How much a script may work. The engine counts in steps of about ten thousand
/// loops or calls, so this is the same on a slow computer. It comes well before
/// the limit on time, which can only say that something took too long.
#[cfg(feature = "script")]
const WORK: usize = 15_000;

/// Runs it to the end, and gives what `end` says. `kit` is how many bytes are the
/// kit's.
#[cfg(feature = "script")]
pub fn run(bytes: &[u8], kit: usize, memory: u64) -> Result<String> {
    use rquickjs::{CatchResultExt, CaughtError, Context, Ctx, Function, Object, Runtime};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn wrong(e: impl std::fmt::Display) -> Error {
        Error::damaged(e.to_string())
    }
    /// What a script threw, in its own words.
    fn thrown(e: CaughtError<'_>) -> Error {
        match e {
            CaughtError::Exception(e) => Error::damaged(e.message().unwrap_or_default()),
            other => Error::damaged(other.to_string()),
        }
    }
    let (kit, text) = bytes
        .split_at_checked(kit)
        .ok_or_else(|| wrong("the kit is not all there"))?;
    let text = std::str::from_utf8(text).map_err(wrong)?;
    let runtime = Runtime::new().map_err(Error::not_working)?;
    runtime.set_memory_limit(usize::try_from(memory).unwrap_or(usize::MAX));
    runtime.set_max_stack_size(768 << 10);
    let context = Context::full(&runtime).map_err(Error::not_working)?;
    let work = Arc::new(AtomicUsize::new(0));
    let counted = work.clone();
    let enough = move || counted.fetch_add(1, Ordering::Relaxed) >= WORK;
    runtime.set_interrupt_handler(Some(Box::new(enough)));
    let tired = || work.load(Ordering::Relaxed) >= WORK;
    let endless = || wrong("it never ends");
    // Everything that waits for something else, after each step. A part that
    // fails is told to the script by the script, and the rest goes on.
    let settle = |ctx: &Ctx<'_>| {
        while ctx.drain_jobs().is_err() {
            if tired() {
                return Err(endless());
            }
        }
        Ok(())
    };
    fn part<'js>(ctx: &Ctx<'js>, name: &str) -> Result<Function<'js>> {
        let kit: Object = ctx.globals().get("kit").catch(ctx).map_err(thrown)?;
        kit.get(name).catch(ctx).map_err(thrown)
    }
    let ran = context.with(|ctx| {
        ctx.eval::<(), _>(kit).catch(&ctx).map_err(thrown)?;
        let [begin, turn, end] = [
            part(&ctx, "begin")?,
            part(&ctx, "turn")?,
            part(&ctx, "end")?,
        ];
        begin.call::<_, ()>((text,)).catch(&ctx).map_err(thrown)?;
        settle(&ctx)?;
        for _ in 0..TURNS {
            let more = turn.call::<_, bool>(()).catch(&ctx).map_err(thrown)?;
            settle(&ctx)?;
            if !more {
                return end.call::<_, String>(()).catch(&ctx).map_err(thrown);
            }
        }
        Err(endless())
    });
    // Whatever it says about being stopped, that is why.
    if tired() { Err(endless()) } else { ran }
}

/// This program was built without an engine, as the ones for phones are.
#[cfg(not(feature = "script"))]
pub fn run(_bytes: &[u8], _kit: usize, _memory: u64) -> Result<String> {
    Err(Error::unsupported("a script"))
}

#[cfg(all(test, feature = "script"))]
mod tests {
    use super::*;

    const KIT: &str = "var left = 3, said = ''; var kit = {
        begin(text) { Promise.resolve().then(() => { said += 'later '; }); said += (0, eval)(text) + ' '; },
        turn() { left -= 1; return left > 0; },
        end() { return said + left; } };";

    fn of(text: &str) -> Result<String> {
        let bytes = [KIT.as_bytes(), text.as_bytes()].concat();
        run(&bytes, KIT.len(), 64 << 20)
    }

    #[test]
    fn it_runs_to_the_end() {
        assert_eq!(of("1 + 1"), Ok("2 later 0".into()));
    }

    #[test]
    fn there_is_nothing_but_the_language() {
        let names = "['require', 'process', 'fetch', 'os', 'std', 'load', 'print', 'console', 'setTimeout', 'WebSocket', 'Deno'].filter((n) => n in globalThis).join()";
        assert_eq!(of(names), Ok(" later 0".into()));
        let loads = of("import('/etc/hosts').then(() => { said += 'loaded'; }, () => {}); ''");
        assert_eq!(loads, Ok(" later 0".into()));
    }

    #[test]
    fn whatever_goes_wrong_is_an_error() {
        for (text, why) in [
            ("throw new Error('sunk')", "sunk"),
            ("(function f() { return f() + 1; })()", "stack"),
            ("'x'.repeat(2 ** 29) + 'y'", ""),
            (
                "const a = []; for (;;) a.push(new Array(1000).fill(1));",
                "",
            ),
            (
                "(function f() { Promise.resolve().then(f); })()",
                "never ends",
            ),
            ("for (;;) {}", "never ends"),
            ("(", ""),
        ] {
            let Err(Error::Damaged { why: got }) = of(text) else {
                panic!("{text} went well");
            };
            assert!(got.contains(why), "{text}: {got}");
        }
        assert!(run(b"abc", 9, 1 << 20).is_err());
        assert!(run(b"\xff", 0, 64 << 20).is_err());
    }
}
