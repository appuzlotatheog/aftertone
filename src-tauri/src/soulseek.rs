use crate::media::{error, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Mutex, MutexGuard,
    },
    thread,
    time::{Duration, Instant},
};

const WORKER: &str = include_str!("../../companion/soulseek/worker.py");
const MAX_LINE: u64 = 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    v: u8,
    id: u64,
    data: Value,
    error: Option<String>,
}

struct Worker {
    child: Child,
    input: ChildStdin,
    replies: mpsc::Receiver<Reply>,
    serial: u64,
}
impl Worker {
    fn start(directory: &Path, downloads: &Path) -> Result<Self> {
        let source = std::env::var_os("AFTERTONE_NICOTINE_SOURCE")
            .map(PathBuf::from)
            .or_else(|| {
                let sibling = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../nicotine-plus");
                sibling
                    .join("pynicotine/__init__.py")
                    .is_file()
                    .then_some(sibling)
            })
            .unwrap_or_default();
        let python = std::env::var_os("AFTERTONE_PYTHON").unwrap_or_else(|| "python3".into());
        let mut cmd = Command::new(python);
        cmd.args(["-I", "-B", "-u", "-c", WORKER])
            .args([
                source.as_os_str(),
                directory.as_os_str(),
                downloads.as_os_str(),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = cmd
            .spawn()
            .map_err(|_| "Could not start Python 3.11 or newer for Soulseek")?;
        let input = child
            .stdin
            .take()
            .ok_or("Could not open the Soulseek command pipe")?;
        let output = child
            .stdout
            .take()
            .ok_or("Could not open the Soulseek reply pipe")?;
        let (send, replies) = mpsc::sync_channel(8);
        thread::spawn(move || {
            let mut reader = BufReader::new(output);
            loop {
                let mut line = Vec::new();
                match (&mut reader)
                    .take(MAX_LINE + 1)
                    .read_until(b'\n', &mut line)
                {
                    Ok(0) | Err(_) => break,
                    _ if line.len() as u64 > MAX_LINE => break,
                    _ => {}
                }
                let Ok(reply) = serde_json::from_slice::<Reply>(&line) else {
                    break;
                };
                if send.send(reply).is_err() {
                    break;
                }
            }
        });
        let worker = Self {
            child,
            input,
            replies,
            serial: 0,
        };
        let reply = worker.receive(0, Duration::from_secs(12))?;
        if let Some(problem) = reply.error {
            return Err(problem);
        }
        Ok(worker)
    }

    fn receive(&self, id: u64, timeout: Duration) -> Result<Reply> {
        let reply = self
            .replies
            .recv_timeout(timeout)
            .map_err(|problem| match problem {
                mpsc::RecvTimeoutError::Timeout => "The Soulseek worker did not respond",
                mpsc::RecvTimeoutError::Disconnected => {
                    "The Soulseek worker terminated unexpectedly"
                }
            })?;
        if reply.v != 1 || reply.id != id {
            return Err("Invalid Soulseek worker reply".into());
        }
        Ok(reply)
    }

    fn request(&mut self, op: &str, body: &Value) -> Result<Reply> {
        self.serial += 1;
        let message = json!({"v":1,"id":self.serial,"op":op,"body":body});
        let bytes = serde_json::to_vec(&message).map_err(error)?;
        if bytes.len() as u64 >= MAX_LINE {
            return Err("Soulseek command is too large".into());
        }
        self.input
            .write_all(&bytes)
            .and_then(|_| self.input.write_all(b"\n"))
            .and_then(|_| self.input.flush())
            .map_err(|_| "The Soulseek command pipe closed")?;
        let timeout = if op == "connect" { 30 } else { 7 };
        self.receive(self.serial, Duration::from_secs(timeout))
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Deserialize)]
pub struct Completion {
    pub id: String,
    pub path: PathBuf,
    pub folder: PathBuf,
    pub managed: bool,
}

pub struct Soulseek {
    directory: PathBuf,
    downloads: PathBuf,
    worker: Mutex<Option<Worker>>,
    closing: AtomicBool,
}

impl Soulseek {
    pub fn new(directory: PathBuf, downloads: PathBuf) -> Self {
        Self {
            directory,
            downloads,
            worker: Mutex::new(None),
            closing: AtomicBool::new(false),
        }
    }

    fn lock(&self) -> Result<MutexGuard<'_, Option<Worker>>> {
        self.worker
            .lock()
            .map_err(|_| "Soulseek worker state is unavailable".into())
    }

    fn request(&self, op: &str, body: &Value, start: bool) -> Result<Value> {
        let mut worker = self.lock()?;
        if self.closing.load(Ordering::Acquire) {
            return Ok(Value::Null);
        }
        if worker.is_none() {
            if !start {
                return Ok(Value::Null);
            }
            worker.replace(Worker::start(&self.directory, &self.downloads)?);
        }
        let response = worker
            .as_mut()
            .ok_or("Soulseek worker is unavailable")?
            .request(op, body);
        match response {
            Ok(reply) => match reply.error {
                Some(error) => Err(error),
                None => Ok(reply.data),
            },
            Err(error) => {
                worker.take();
                Err(error)
            }
        }
    }

    pub fn ui_request(&self, op: &str, body: &Value) -> Result<Value> {
        if !matches!(
            op,
            "snapshot"
                | "connect"
                | "disconnect"
                | "reconnect"
                | "search"
                | "cancel_search"
                | "download"
                | "cancel"
                | "retry"
                | "remove"
                | "browse"
                | "configure"
                | "message"
                | "join"
                | "leave"
                | "room_message"
                | "wishlist_add"
                | "wishlist_remove"
                | "ban"
                | "unban"
                | "ignore"
                | "unignore"
                | "privileges"
                | "check_port"
                | "cancel_upload"
                | "retry_upload"
                | "remove_upload"
        ) {
            return Err("Unknown Soulseek command".into());
        }
        if !body.is_object() {
            return Err("Invalid Soulseek command arguments".into());
        }
        self.request(op, body, true)
    }

    pub fn folder(&self, op: &str, path: &Path) -> Result<()> {
        if !matches!(op, "share" | "unshare" | "directory") {
            return Err("Unknown Soulseek folder action".into());
        }
        let path = path
            .canonicalize()
            .map_err(|_| "Selected folder is unavailable")?;
        if path.starts_with(&self.downloads)
            || self.downloads.starts_with(&path)
            || path.starts_with(&self.directory)
            || self.directory.starts_with(&path)
        {
            return Err("Choose a folder outside Aftertone’s private storage".into());
        }
        self.request(op, &json!({"path":path}), true)?;
        Ok(())
    }

    pub fn completed(&self) -> Result<Vec<Completion>> {
        // The catalogue and local player remain usable without starting Python.
        let value = self.request("completed", &json!({}), false)?;
        if value.is_null() {
            return Ok(Vec::new());
        }
        serde_json::from_value(value).map_err(error)
    }

    pub fn acknowledge(&self, id: &str, file: Option<i64>) {
        let _ = self.request("ack", &json!({"id":id,"file":file}), false);
    }

    pub fn close(&self) {
        self.closing.store(true, Ordering::Release);
        self.shutdown();
    }

    fn shutdown(&self) {
        let Ok(mut slot) = self.lock() else { return };
        if let Some(mut worker) = slot.take() {
            let _ = worker.request("shutdown", &json!({}));
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline {
                if worker.child.try_wait().ok().flatten().is_some() {
                    return;
                }
                thread::sleep(Duration::from_millis(30));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires the local Nicotine+ 3.4 checkout and Python"]
    fn real_core_lifecycle_offline() {
        let root =
            std::env::temp_dir().join(format!("aftertone-soulseek-test-{}", std::process::id()));
        let downloads = root.join("managed-audio");
        std::fs::create_dir_all(&downloads).unwrap();
        let manager = Soulseek::new(root.join("core"), downloads);
        let overview = manager.ui_request("snapshot", &json!({})).unwrap();
        assert_eq!(overview["state"], "disconnected");
        assert!(overview["core"].as_str().unwrap().starts_with("3.4."));
        assert_eq!(overview["results"].as_array().unwrap().len(), 0);
        assert!(manager
            .ui_request("search", &json!({"query":"Aftertone"}))
            .is_err());
        assert!(manager
            .ui_request("download", &json!({"id":"fake","authorized":true}))
            .is_err());
        manager.shutdown();
        assert!(manager.lock().unwrap().is_none());
        assert!(manager.completed().unwrap().is_empty());
        let snapshot = manager.ui_request("snapshot", &json!({})).unwrap();
        assert_eq!(snapshot["state"], "disconnected");
        {
            let mut slot = manager.lock().unwrap();
            let child = &mut slot.as_mut().unwrap().child;
            child.kill().unwrap();
            child.wait().unwrap();
        }
        assert!(manager.ui_request("snapshot", &json!({})).is_err());
        assert_eq!(
            manager.ui_request("snapshot", &json!({})).unwrap()["state"],
            "disconnected"
        );
        manager.shutdown();
        std::fs::remove_dir_all(root).unwrap();
    }
}
