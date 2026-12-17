use super::{Session, protocol::*};
use crate::{Error, Result, paths, require};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

impl Session {
    fn locate(&self, root: &Path, item: &MediaRef) -> Result<File> {
        let denied = Error("rejected");
        let view = self.views.get(&item.scope).ok_or(denied)?;
        let pos = item.position.fixture_v1;
        require(pos > 0 && pos <= view.high, "rejected")?;
        let rows = view.rows(&item.scope, pos - 1, 1)?;
        let row = rows.first().ok_or(denied)?;
        require(
            row.position == item.position && row.digest()? == item.row_hash,
            "rejected",
        )?;
        let metadata = match &row.fields {
            Fields::Wechat {
                local_type: 3,
                packed_info_data,
                ..
            } => packed_info_data,
            Fields::Qq {
                fixture_image: Some(image),
                ..
            } => image,
            _ => return Err(denied),
        };
        let meta: serde_json::Value =
            serde_json::from_slice(metadata.bytes().map_err(|_| denied)?).map_err(|_| denied)?;
        let rel = meta["fixture_media"].as_str().ok_or(denied)?;
        let path = paths::relative(&root.join("media"), rel)?;
        paths::regular(&path, false)
    }
    pub(super) fn media(
        &self,
        root: &Path,
        item: MediaRef,
        offset: u64,
        limit: u32,
    ) -> Result<Response> {
        require((1..=BLOCK).contains(&limit), "block_limit")?;
        let mut file = match self.locate(root, &item) {
            Ok(f) => f,
            Err(Error("missing")) => return Ok(Response::Media(MediaReply::Missing)),
            Err(Error("path" | "file_alias" | "rejected")) => {
                return Ok(Response::Media(MediaReply::Rejected));
            }
            Err(e) => return Err(e),
        };
        let total = file.metadata()?.len();
        require(total <= OBJECT, "object_limit")?;
        require(offset <= total, "offset")?;
        let n = (total - offset).min(u64::from(limit));
        let mut bytes = vec![0; n as usize];
        file.seek(SeekFrom::Start(offset))?;
        file.read_exact(&mut bytes)?;
        Ok(Response::Media(MediaReply::Chunk {
            offset,
            total,
            eof: offset + n == total,
            bytes,
        }))
    }
}
