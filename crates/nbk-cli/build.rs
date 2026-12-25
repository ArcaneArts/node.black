//! Puts the web app in the program: whatever is in `apps/web/dist` right now.
//! Build it first with `pnpm --filter @node-black/web build`. Without it the
//! program works and says that the web app is missing.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

fn main() -> io::Result<()> {
    let here = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets this"));
    let web = here.join("../../apps/web/dist");
    println!("cargo::rerun-if-changed={}", web.display());
    let mut files = Vec::new();
    collect(&web, &web, &mut files)?;
    files.sort();
    let mut out = String::from("&[\n");
    for (name, path) in files {
        let path = path.canonicalize()?;
        writeln!(out, "    ({name:?}, include_bytes!({path:?})),").expect("memory");
    }
    out.push_str("]\n");
    let to = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets this"));
    fs::write(to.join("web.rs"), out)
}

fn collect(top: &Path, folder: &Path, out: &mut Vec<(String, PathBuf)>) -> io::Result<()> {
    let entries = match fs::read_dir(folder) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    for entry in entries {
        let path = entry?.path();
        if path.is_dir() {
            collect(top, &path, out)?;
        } else if path.extension().is_none_or(|ending| ending != "map") {
            let name = path.strip_prefix(top).expect("it is in there");
            out.push((name.to_string_lossy().replace('\\', "/"), path));
        }
    }
    Ok(())
}
