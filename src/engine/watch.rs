use super::sync_once;
use crate::{Result, require};
use std::{path::Path, thread, time::Duration};

pub fn watch(source: &Path, store: &Path, interval_ms: u64, max_polls: u32) -> Result<()> {
    require(
        (1..=60000).contains(&interval_ms) && (1..=10000).contains(&max_polls),
        "poll_limit",
    )?;
    for round in 1..=max_polls {
        sync_once(source, store, 16)?;
        #[cfg(feature = "fault-injection")]
        crate::gate("poll_gate", "poll_complete", round < max_polls)?;
        if round < max_polls {
            thread::sleep(Duration::from_millis(interval_ms));
        }
    }
    Ok(())
}
