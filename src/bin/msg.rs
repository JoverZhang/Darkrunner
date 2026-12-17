use darkrunner::{Error, Result, engine, events};
use std::{collections::BTreeMap, env, path::Path, process::ExitCode};
const USAGE: Error = Error("usage");

fn run() -> Result<()> {
    let mut args = env::args_os()
        .skip(1)
        .map(|s| s.into_string().map_err(|_| USAGE));
    let verb = args.next().ok_or(USAGE)??;
    let mut options = BTreeMap::new();
    while let Some(key) = args.next() {
        if options.insert(key?, args.next().ok_or(USAGE)??).is_some() {
            return Err(USAGE);
        }
    }
    let get = |k: &str| {
        options
            .get(k)
            .map(String::as_str)
            .filter(|s| !s.is_empty())
            .ok_or(USAGE)
    };
    let store = Path::new(get("--store")?);
    match (verb.as_str(), options.len()) {
        ("import", 3) => engine::import(Path::new(get("--input")?), get("--format")?, store),
        ("receive", 4) => engine::receive(
            Path::new(get("--request-file")?),
            get("--since")?.parse().map_err(|_| USAGE)?,
            get("--until")?.parse().map_err(|_| USAGE)?,
            store,
        ),
        ("sync", 3) => engine::sync_once(
            Path::new(get("--source")?),
            store,
            get("--page-size")?.parse().map_err(|_| USAGE)?,
        ),
        ("watch", 4) => engine::watch(
            Path::new(get("--source")?),
            store,
            get("--interval-ms")?.parse().map_err(|_| USAGE)?,
            get("--max-polls")?.parse().map_err(|_| USAGE)?,
        ),
        ("events", 2) => events(store, get("--after")?.parse().map_err(|_| USAGE)?),
        _ => Err(USAGE),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}", e.0);
            ExitCode::FAILURE
        }
    }
}
