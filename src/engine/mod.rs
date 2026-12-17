mod import;
mod watch;
pub use import::{import, receive};
pub use watch::watch;

use crate::{
    Error, Result,
    archive::Writer,
    driver::{
        client::{DriverClient, MessageDriver},
        manifest,
        protocol::*,
    },
    message::{Message, decode::decode},
    paths, require,
};
use std::path::Path;

pub(crate) struct CommitBatch {
    pub expected: Option<Checkpoint>,
    pub next: Checkpoint,
    pub rows: Vec<(Message, SourceRow)>,
}

fn validate_page(
    window: &ScopeWindow,
    expected: Option<Checkpoint>,
    req: &PageRequest,
    page: Page,
) -> Result<Option<CommitBatch>> {
    require(
        page.scope == window.scope && page.rows.len() <= req.limit as usize,
        "page",
    )?;
    let high = window.high.fixture_v1;
    if page.rows.is_empty() {
        require(
            req.after == window.high && page.next == req.after && !page.has_more,
            "empty_page",
        )?;
        return Ok(None);
    }
    let mut previous = req.after.fixture_v1;
    for row in &page.rows {
        let p = row.position.fixture_v1;
        require(p > previous && p <= high, "row_order")?;
        previous = p;
    }
    let last = page.rows.last().ok_or(Error("page"))?;
    require(page.next == last.position, "next")?;
    require(
        page.has_more == (page.next.fixture_v1 < high)
            && (!page.has_more || page.rows.len() == req.limit as usize),
        "has_more",
    )?;
    let next = Checkpoint {
        scope: page.scope,
        position: page.next,
        anchor: last.digest()?,
    };
    let mut rows = Vec::new();
    for source in page.rows {
        rows.push((decode(&window.scope, &source)?, source));
    }
    Ok(Some(CommitBatch {
        expected,
        next,
        rows,
    }))
}

pub fn sync_once(source: &Path, store: &Path, limit: u32) -> Result<()> {
    require((1..=PAGE).contains(&limit), "page_limit")?;
    let (source, store) = paths::disjoint(source, store)?;
    let writer = Writer::acquire(&store)?;
    let objects = crate::media::ObjectStore::checked(&store)?;
    let scopes = manifest(&source)?;
    let (binding, resume) = writer.prepare(&scopes)?;
    let mut driver = DriverClient::start(&source)?;
    let windows = driver.open(resume.clone())?;
    #[cfg(feature = "fault-injection")]
    crate::gate("snapshot_gate", "snapshot_ready", true)?;
    require(windows.len() == scopes.len(), "windows")?;
    for (window, scope) in windows.iter().zip(&scopes) {
        require(window.scope == *scope, "windows")?;
        let previous = resume.iter().find(|c| c.scope == *scope);
        require(
            window.high.fixture_v1 >= previous.map_or(0, |c| c.position.fixture_v1),
            "watermark",
        )?;
        require(
            window.previous_anchor.as_ref() == previous.map(|c| &c.anchor),
            "anchor",
        )?;
    }
    let mut db = writer.initialize()?;
    db.bind(&binding)?;
    for window in windows {
        let mut expected = resume.iter().find(|c| c.scope == window.scope).cloned();
        loop {
            let after = expected
                .as_ref()
                .map_or(Cursor { fixture_v1: 0 }, |c| c.position);
            let req = PageRequest {
                scope: window.scope.clone(),
                after,
                limit,
            };
            let page = driver.read_page(req.clone())?;
            let more = page.has_more;
            let Some(batch) = validate_page(&window, expected, &req, page)? else {
                break;
            };
            expected = Some(db.commit_page(batch)?);
            if !more {
                break;
            }
        }
    }
    crate::media::recover_media(&db, &mut driver, &objects)?;
    driver.close()
}
