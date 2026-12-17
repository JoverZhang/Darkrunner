pub(crate) mod client;
mod media;
pub(crate) mod protocol;
mod qq;
mod wechat;

use crate::{
    Error, Result,
    message::{Conversation, Source},
    paths, require,
};
use protocol::*;
use rusqlite::{Connection, OpenFlags, limits::Limit, params};
use serde::Deserialize;
use std::{
    collections::{HashMap, HashSet},
    io::{BufRead, Read, Write},
    os::unix::fs::MetadataExt,
    path::Path,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    fixture_version: u16,
    dataset: String,
    sources: Vec<Shard>,
}
#[derive(Deserialize)]
struct Shard {
    file: String,
    #[serde(flatten)]
    chat: Conversation,
}

pub(crate) fn manifest(root: &Path) -> Result<Vec<Scope>> {
    let path = paths::relative(root, "manifest.json")?;
    let input: Manifest = serde_json::from_slice(&paths::read_bounded(&path, FRAME)?)?;
    require(
        input.fixture_version == 1 && !input.sources.is_empty(),
        "manifest",
    )?;
    // The dataset appears once on disk but once per scope on the wire.
    require(
        input.dataset.len().saturating_mul(input.sources.len()) <= FRAME,
        "frame_limit",
    )?;
    let mut seen = HashSet::new();
    let mut scopes = Vec::new();
    for shard in input.sources {
        for name in [
            &input.dataset,
            &shard.file,
            &shard.chat.account,
            &shard.chat.peer,
        ] {
            require(!name.is_empty() && name.len() <= FIELD, "manifest")?;
        }
        paths::relative(root, &shard.file)?;
        let scope = Scope {
            dataset: input.dataset.clone(),
            file: shard.file,
            chat: shard.chat,
        };
        require(seen.insert(scope.clone()), "duplicate_scope")?;
        scopes.push(scope);
    }
    Ok(scopes)
}

struct View {
    db: Connection,
    high: i64,
    selection: String,
    columns: String,
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum Affinity {
    Integer,
    Text,
    Blob,
    Real,
    Numeric,
}

// SQLite applies these substring rules in order. The declared affinity is
// independent of the storage class of any particular value in the column.
fn affinity(declared: &str) -> Affinity {
    let name = declared.to_ascii_uppercase();
    if name.contains("INT") {
        Affinity::Integer
    } else if ["CHAR", "CLOB", "TEXT"].iter().any(|s| name.contains(s)) {
        Affinity::Text
    } else if name.is_empty() || name.contains("BLOB") {
        Affinity::Blob
    } else if ["REAL", "FLOA", "DOUB"].iter().any(|s| name.contains(s)) {
        Affinity::Real
    } else {
        Affinity::Numeric
    }
}

fn check_table(db: &Connection, table: &str, columns: &[(&str, Affinity)]) -> Result<()> {
    let plain: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_list
           WHERE schema='main' AND name=? AND type='table' AND wr=0)",
        [table],
        |r| r.get(0),
    )?;
    // Generated columns can shadow rowid, even on a regular rowid table.
    let mut stmt = db.prepare("SELECT name,type,hidden FROM pragma_table_xinfo(?)")?;
    let found = stmt
        .query_map([table], |r| {
            let declared: String = r.get(1)?;
            Ok((
                r.get::<_, String>(0)?,
                affinity(&declared),
                r.get::<_, i64>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    require(
        plain
            && found.len() == columns.len()
            && columns.iter().all(|(name, kind)| {
                found
                    .iter()
                    .any(|(s, actual, hidden)| *hidden == 0 && s == name && actual == kind)
            }),
        "layout",
    )
}

impl View {
    fn open(path: &Path, scope: &Scope) -> Result<Self> {
        let mut file = paths::regular(path, false)?;
        let mut header = [0; 20];
        file.read_exact(&mut header)
            .map_err(|_| Error("sqlite_header"))?;
        require(
            &header[..16] == b"SQLite format 3\0" && header[18..] == [1, 1],
            "sqlite_header",
        )?;
        for suffix in ["-wal", "-shm", "-journal"] {
            let mut companion = path.as_os_str().to_owned();
            companion.push(suffix);
            require(
                paths::metadata(Path::new(&companion))?.is_none(),
                "sqlite_companion",
            )?;
        }
        let db = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        db.set_limit(Limit::SQLITE_LIMIT_LENGTH, FRAME as i32)?;
        db.execute_batch(
            "PRAGMA trusted_schema=OFF; PRAGMA query_only=ON; PRAGMA temp_store=MEMORY; BEGIN;",
        )?;
        let (table, predicate, columns) = match scope.chat.source {
            Source::Wechat => {
                check_table(&db, "Name2Id", &[("user_name", Affinity::Text)])?;
                (
                    wechat::table(&scope.chat.peer),
                    "?1 IS NOT NULL".to_owned(),
                    wechat::COLUMNS.to_vec(),
                )
            }
            Source::Qq => {
                let (table, col) = qq::table(scope.chat.kind);
                let mut cols = qq::COLUMNS.to_vec();
                cols.push((col, Affinity::Text));
                if db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM pragma_table_xinfo(?) WHERE name='fixture_image')",
                    [table],
                    |row| row.get::<_, bool>(0),
                )? {
                    cols.push(("fixture_image", Affinity::Blob));
                }
                (
                    table.to_owned(),
                    format!("\"{col}\" COLLATE BINARY = ?1"),
                    cols,
                )
            }
        };
        check_table(&db, &table, &columns)?;
        let columns = columns
            .iter()
            .map(|(s, _)| format!("\"{s}\""))
            .collect::<Vec<_>>()
            .join(",");
        let selection = format!("FROM \"{table}\" WHERE {predicate}");
        let (low, high): (i64, i64) = db.query_row(
            &format!("SELECT coalesce(min(rowid),1),coalesce(max(rowid),0) {selection}"),
            [&scope.chat.peer],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        require(low > 0, "rowid")?;
        Ok(Self {
            db,
            high,
            selection,
            columns,
        })
    }
    fn rows(&self, scope: &Scope, after: i64, limit: u32) -> Result<Vec<SourceRow>> {
        let sql = format!(
            "SELECT rowid,{} {} AND rowid>?2 AND rowid<=?3 ORDER BY rowid LIMIT ?4",
            self.columns, self.selection
        );
        let mut stmt = self.db.prepare(&sql)?;
        let mut query = stmt.query(params![scope.chat.peer, after, self.high, limit])?;
        let mut rows = Vec::new();
        while let Some(row) = query.next()? {
            let fields = match scope.chat.source {
                Source::Wechat => wechat::fields(&self.db, row)?,
                Source::Qq => qq::fields(row)?,
            };
            rows.push(SourceRow {
                position: Cursor {
                    fixture_v1: row.get(0)?,
                },
                fields,
            });
        }
        Ok(rows)
    }
    fn anchor(&self, scope: &Scope, pos: i64) -> Result<String> {
        require(pos > 0 && self.high >= pos, "watermark")?;
        let rows = self.rows(scope, pos - 1, 1)?;
        rows.first()
            .filter(|row| row.position.fixture_v1 == pos)
            .ok_or(Error("anchor"))?
            .digest()
    }
}

#[derive(Default)]
struct Session {
    views: HashMap<Scope, View>,
}
impl Session {
    fn open(&mut self, root: &Path, resume: Vec<Checkpoint>) -> Result<Response> {
        let mut bindings = HashMap::new();
        let mut selections = HashSet::new();
        let mut windows = Vec::new();
        let mut checkpoints = HashMap::new();
        for c in resume {
            require(
                checkpoints.insert(c.scope.clone(), c).is_none(),
                "checkpoint",
            )?;
        }
        for scope in manifest(root)? {
            let path = paths::relative(root, &scope.file)?;
            let m = paths::regular(&path, false)?.metadata()?;
            let physical = (m.dev(), m.ino());
            let chat = &scope.chat;
            let binding = (chat.source, chat.account.clone());
            if let Some(previous) = bindings.insert(physical, binding.clone()) {
                require(previous == binding, "binding")?;
            }
            let selection = match chat.source {
                Source::Wechat => (wechat::table(&chat.peer), String::new()),
                Source::Qq => (qq::table(chat.kind).0.to_owned(), chat.peer.clone()),
            };
            require(selections.insert((physical, selection)), "selection")?;
            let view = View::open(&path, &scope)?;
            let previous_anchor = if let Some(c) = checkpoints.remove(&scope) {
                let anchor = view.anchor(&scope, c.position.fixture_v1)?;
                require(anchor == c.anchor, "anchor")?;
                Some(anchor)
            } else {
                None
            };
            windows.push(ScopeWindow {
                scope: scope.clone(),
                high: Cursor {
                    fixture_v1: view.high,
                },
                previous_anchor,
            });
            self.views.insert(scope, view);
        }
        require(checkpoints.is_empty(), "checkpoint")?;
        Ok(Response::Opened(windows))
    }
    fn page(&self, request: PageRequest) -> Result<Response> {
        require((1..=PAGE).contains(&request.limit), "page_limit")?;
        let scope = request.scope;
        let view = self.views.get(&scope).ok_or(Error("scope"))?;
        require(
            (0..=view.high).contains(&request.after.fixture_v1),
            "cursor",
        )?;
        let rows = view.rows(&scope, request.after.fixture_v1, request.limit)?;
        let next = rows.last().map_or(request.after, |r| r.position);
        Ok(Response::Page(Page {
            scope,
            rows,
            next,
            has_more: next.fixture_v1 < view.high,
        }))
    }
}

pub fn serve(root: &Path, mut input: impl BufRead, mut output: impl Write) -> Result<()> {
    let root = paths::absolute(root)?;
    let mut session = Session::default();
    let mut id = None;
    for request_id in 1u64.. {
        let f: Frame<Request> = read(&mut input)?;
        require(
            f.version == VERSION && f.request_id == request_id && f.session == id,
            "protocol",
        )?;
        let result = match f.body {
            Request::Open { resume } if id.is_none() => {
                id = Some(u64::from(std::process::id()));
                session.open(&root, resume)
            }
            Request::ReadPage(req) if id.is_some() => session.page(req),
            Request::ReadMedia {
                item,
                offset,
                limit,
            } if id.is_some() => session.media(&root, item, offset, limit),
            Request::Close if id.is_some() => Ok(Response::Closed),
            _ => Err(Error("protocol")),
        };
        let done = matches!(result, Err(_) | Ok(Response::Closed));
        let mut frame = Frame {
            version: VERSION,
            request_id,
            session: id,
            body: result.unwrap_or_else(|e| Response::Failed(e.0.into())),
        };
        let packet = match encode(&frame) {
            Ok(packet) => packet,
            Err(e) => {
                frame.body = Response::Failed(e.0.into());
                output.write_all(&encode(&frame)?)?;
                output.flush()?;
                return Ok(());
            }
        };
        output.write_all(&packet)?;
        output.flush()?;
        if done {
            return Ok(());
        }
    }
    Err(Error("protocol"))
}
