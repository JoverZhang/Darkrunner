mod archive;
pub mod driver;
pub mod engine;
mod media;
mod message;
mod paths;

pub use archive::event::events;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct Error(pub &'static str);
pub type Result<T> = std::result::Result<T, Error>;

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::NotFound => Self("missing"),
            std::io::ErrorKind::PermissionDenied => Self("permission"),
            std::io::ErrorKind::NotADirectory | std::io::ErrorKind::InvalidFilename => Self("path"),
            _ => Self("io"),
        }
    }
}
impl From<rusqlite::Error> for Error {
    fn from(_: rusqlite::Error) -> Self {
        Self("database")
    }
}
impl From<serde_json::Error> for Error {
    fn from(_: serde_json::Error) -> Self {
        Self("json")
    }
}

fn require(cond: bool, code: &'static str) -> Result<()> {
    if cond { Ok(()) } else { Err(Error(code)) }
}
#[cfg(feature = "fault-injection")]
fn interrupt(point: &str, status: i32) {
    if std::env::var("MSG_TEST_FAULT").as_deref() == Ok(point) {
        std::process::exit(status);
    }
}
#[cfg(feature = "fault-injection")]
fn gate(point: &str, marker: &str, wait: bool) -> Result<()> {
    use std::io::Read;
    if std::env::var("MSG_TEST_FAULT").as_deref() == Ok(point) {
        eprintln!("{marker}");
        if wait {
            let mut buf = [0; 5];
            std::io::stdin().read_exact(&mut buf)?;
            require(&buf == b"next\n", "gate")?;
        }
    }
    Ok(())
}
