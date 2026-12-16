use super::protocol::*;
use crate::{Error, Result, require};
use std::{
    io::{BufReader, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel},
    thread,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(3);
pub trait MessageDriver {
    fn open(&mut self, resume: Vec<Checkpoint>) -> Result<Vec<ScopeWindow>>;
    fn read_page(&mut self, req: PageRequest) -> Result<Page>;
    fn read_media(&mut self, item: &MediaRef, offset: u64) -> Result<MediaReply>;
    fn close(self) -> Result<()>;
}

pub struct DriverClient {
    child: Child,
    requests: SyncSender<Vec<u8>>,
    responses: Receiver<Result<Frame<Response>>>,
    id: u64,
    session: Option<u64>,
}

impl DriverClient {
    pub fn start(source: &Path) -> Result<Self> {
        let mut exe = std::env::current_exe()?;
        exe.set_file_name("msg-driver");
        let mut child = Command::new(exe)
            .arg("--source")
            .arg(source)
            .env_clear()
            .current_dir("/")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| Error("driver_start"))?;
        let mut input = BufReader::new(child.stdout.take().ok_or(Error("pipe"))?);
        let mut output = child.stdin.take().ok_or(Error("pipe"))?;
        let (requests, packets) = sync_channel::<Vec<u8>>(1);
        let (results, responses) = sync_channel(1);
        let client = Self {
            child,
            requests,
            responses,
            id: 0,
            session: None,
        };
        // Both pipe writes and reads share a single deadline. Dropping the client
        // kills the child and releases the worker even if the pipe was blocked.
        thread::Builder::new().spawn(move || {
            for packet in packets {
                let result = output
                    .write_all(&packet)
                    .map_err(|_| Error("driver_exit"))
                    .and_then(|()| read(&mut input));
                let failed = result.is_err();
                if results.send(result).is_err() || failed {
                    break;
                }
            }
        })?;
        Ok(client)
    }

    fn request(&mut self, body: Request) -> Result<Response> {
        self.id += 1;
        let frame = Frame {
            version: VERSION,
            session: self.session,
            request_id: self.id,
            body,
        };
        self.requests
            .send(encode(&frame)?)
            .map_err(|_| Error("driver_exit"))?;
        let reply = self.responses.recv_timeout(TIMEOUT).map_err(|e| match e {
            RecvTimeoutError::Timeout => Error("driver_timeout"),
            RecvTimeoutError::Disconnected => Error("driver_exit"),
        })??;
        require(
            reply.version == VERSION && reply.request_id == self.id,
            "protocol",
        )?;
        if self.id == 1 {
            require(reply.session.is_some_and(|n| n > 0), "session")?;
            self.session = reply.session;
        } else {
            require(self.session == reply.session, "session")?;
        }
        if let Response::Failed(code) = reply.body {
            // Never forward free-form strings from a peer.
            let allowed = [
                "manifest",
                "path",
                "layout",
                "missing",
                "file_alias",
                "sqlite_header",
                "sqlite_companion",
                "duplicate_scope",
                "binding",
                "selection",
                "anchor",
                "checkpoint",
                "watermark",
                "field_limit",
                "page_limit",
                "frame_limit",
                "permission",
                "database",
                "encoding",
                "rowid",
                "mapping",
                "invalid_number",
                "object_limit",
                "block_limit",
                "offset",
                "io",
            ];
            return Err(Error(
                allowed
                    .into_iter()
                    .find(|x| *x == code)
                    .unwrap_or("driver_failed"),
            ));
        }
        Ok(reply.body)
    }
}
impl MessageDriver for DriverClient {
    fn open(&mut self, resume: Vec<Checkpoint>) -> Result<Vec<ScopeWindow>> {
        match self.request(Request::Open { resume })? {
            Response::Opened(w) => Ok(w),
            _ => Err(Error("protocol")),
        }
    }
    fn read_page(&mut self, req: PageRequest) -> Result<Page> {
        match self.request(Request::ReadPage(req))? {
            Response::Page(p) => Ok(p),
            _ => Err(Error("protocol")),
        }
    }
    fn read_media(&mut self, item: &MediaRef, offset: u64) -> Result<MediaReply> {
        match self.request(Request::ReadMedia {
            item: item.clone(),
            offset,
            limit: BLOCK,
        })? {
            Response::Media(m) => Ok(m),
            _ => Err(Error("protocol")),
        }
    }
    fn close(mut self) -> Result<()> {
        require(
            matches!(self.request(Request::Close)?, Response::Closed),
            "protocol",
        )?;
        let end = Instant::now() + TIMEOUT;
        loop {
            if let Some(status) = self.child.try_wait()? {
                return require(status.success(), "driver_exit");
            }
            require(Instant::now() < end, "driver_timeout")?;
            thread::sleep(Duration::from_millis(2));
        }
    }
}

impl Drop for DriverClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
