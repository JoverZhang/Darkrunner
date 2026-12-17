mod object;
use crate::{
    Result,
    archive::Archive,
    driver::{
        client::MessageDriver,
        protocol::{BLOCK, MediaRef, MediaReply, OBJECT},
    },
    require,
};
pub(crate) use object::ObjectStore;

pub(crate) struct MediaJob {
    pub key: String,
    pub source: MediaRef,
    pub expected: Option<String>,
}

pub fn recover_media(
    db: &Archive,
    driver: &mut impl MessageDriver,
    objects: &ObjectStore,
) -> Result<()> {
    let mut after = String::new();
    while let Some(job) = db.next_job(&after)? {
        let status = recover_one(db, driver, objects, &job)?;
        db.media_status(&job.key, status)?;
        after = job.key;
    }
    Ok(())
}

fn recover_one(
    db: &Archive,
    driver: &mut impl MessageDriver,
    objects: &ObjectStore,
    job: &MediaJob,
) -> Result<&'static str> {
    objects.clear_stale(&job.key)?;
    if let Some(expected) = &job.expected
        && objects.verify(expected)?
    {
        return Ok("available");
    }
    let mut stage = objects.stage(&job.key)?;
    let mut offset = 0;
    let mut size = None;
    loop {
        match driver.read_media(&job.source, offset)? {
            MediaReply::Missing if size.is_none() => return Ok("missing"),
            MediaReply::Rejected if size.is_none() => return Ok("rejected"),
            MediaReply::Missing | MediaReply::Rejected => {
                return Err(crate::Error("media_interrupted"));
            }
            MediaReply::Chunk {
                offset: actual,
                total,
                eof,
                bytes,
            } => {
                require(total <= OBJECT, "object_limit")?;
                require(
                    offset == actual && offset <= total && size.is_none_or(|s| s == total),
                    "media_offset",
                )?;
                let length = (total - offset).min(u64::from(BLOCK));
                require(
                    bytes.len() as u64 == length && eof == (offset + length == total),
                    "media_length",
                )?;
                stage.append(&bytes)?;
                offset += length;
                size = Some(total);
                if eof {
                    break;
                }
            }
        }
    }
    let digest = stage.digest()?;
    db.expect(&job.key, &digest)?;
    #[cfg(feature = "fault-injection")]
    crate::interrupt("before_publish", 73);
    objects.publish(&stage, &digest)?;
    drop(stage);
    #[cfg(feature = "fault-injection")]
    crate::interrupt("after_publish", 74);
    Ok("available")
}
