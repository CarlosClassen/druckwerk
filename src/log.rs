// SPDX-License-Identifier: GPL-3.0-only
//! Bounded live journal plus private, rotated JSON Lines files per server session.
use serde::Serialize;
use std::{
    cell::Cell,
    collections::VecDeque,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    sync::{Mutex, OnceLock},
};
const FILE_LIMIT: u64 = 16 * 1024 * 1024;
const FILES: u64 = 4;
#[derive(Clone, Serialize)]
pub struct Event {
    seq: u64,
    time: String,
    session: String,
    request: Option<u64>,
    level: &'static str,
    source: &'static str,
    message: String,
}
struct Disk {
    dir: PathBuf,
    session: String,
    part: u64,
    size: u64,
    file: File,
}
impl Disk {
    fn open_part(dir: &std::path::Path, session: &str, part: u64) -> io::Result<File> {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        opts.open(dir.join(format!("druckwerk-{session}-{part:04}.jsonl")))
    }
    fn new(dir: PathBuf, session: String) -> io::Result<Self> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            let mut b = fs::DirBuilder::new();
            b.recursive(true).mode(0o700).create(&dir)?;
        }
        #[cfg(not(unix))]
        fs::create_dir_all(&dir)?;
        let file = Self::open_part(&dir, &session, 0)?;
        Ok(Self {
            dir,
            session,
            part: 0,
            size: 0,
            file,
        })
    }
    fn append(&mut self, line: &[u8]) -> io::Result<()> {
        if self.size > 0 && self.size + line.len() as u64 > FILE_LIMIT {
            let next = self.part + 1;
            let file = Self::open_part(&self.dir, &self.session, next)?;
            self.file = file;
            self.part = next;
            self.size = 0;
            if next >= FILES {
                fs::remove_file(self.dir.join(format!(
                    "druckwerk-{}-{:04}.jsonl",
                    self.session,
                    next - FILES
                )))?;
            }
        }
        self.file.write_all(line)?;
        self.size += line.len() as u64;
        Ok(())
    }
}
struct Journal {
    seq: u64,
    bytes: usize,
    events: VecDeque<Event>,
    session: String,
    disk: Option<Disk>,
    disk_state: String,
}
impl Default for Journal {
    fn default() -> Self {
        Self {
            seq: 0,
            bytes: 0,
            events: VecDeque::new(),
            session: format!(
                "{}-{}-{:016x}",
                chrono::Utc::now().format("%Y%m%dT%H%M%SZ"),
                std::process::id(),
                rand::random::<u64>()
            ),
            disk: None,
            disk_state: "memory only".into(),
        }
    }
}
static JOURNAL: OnceLock<Mutex<Journal>> = OnceLock::new();
static REQUESTS: AtomicU64 = AtomicU64::new(1);
thread_local! {static REQUEST:Cell<Option<u64>>=const{Cell::new(None)};}
pub fn init() {
    JOURNAL.get_or_init(|| Mutex::new(Journal::default()));
}
pub fn start_disk() {
    init();
    let mut j = JOURNAL
        .get()
        .unwrap()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if std::env::var_os("DRUCKWERK_LOG_DIR").is_some_and(|s| s == "off") {
        j.disk_state = "disabled".into();
        return;
    }
    let dir = std::env::var_os("DRUCKWERK_LOG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::var_os("XDG_STATE_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    PathBuf::from(
                        std::env::var_os("HOME")
                            .or_else(|| std::env::var_os("USERPROFILE"))
                            .unwrap_or_default(),
                    )
                    .join(".local/state")
                })
                .join("druckwerk/logs")
        });
    match Disk::new(dir.clone(), j.session.clone()) {
        Ok(d) => {
            j.disk = Some(d);
            j.disk_state = format!("recording / {}", dir.display());
        }
        Err(e) => {
            j.disk_state = format!("disk error / {e}");
            eprintln!("DRUCKWERK journal: {}", j.disk_state);
        }
    }
}
pub struct Scope;
impl Scope {
    pub fn new() -> (Self, u64) {
        let id = REQUESTS.fetch_add(1, Ordering::Relaxed);
        REQUEST.with(|r| r.set(Some(id)));
        (Self, id)
    }
}
impl Drop for Scope {
    fn drop(&mut self) {
        REQUEST.with(|r| r.set(None));
    }
}
fn line(e: &Event) -> Vec<u8> {
    let mut b = serde_json::to_vec(e).expect("serializable event");
    b.push(b'\n');
    b
}
pub fn event(level: &'static str, source: &'static str, message: impl Into<String>) {
    let message = message.into();
    let time = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let request = REQUEST.with(|r| r.get());
    if (JOURNAL.get().is_some() && level != "wire")
        || std::env::var_os("DRUCKWERK_USB_TRACE").is_some()
    {
        eprintln!(
            "{time} [{source}/{level}] {} {}",
            request.map(|n| format!("#{n}")).unwrap_or_default(),
            message.escape_debug()
        );
    }
    if let Some(j) = JOURNAL.get() {
        let mut j = j.lock().unwrap_or_else(|e| e.into_inner());
        j.seq += 1;
        let e = Event {
            seq: j.seq,
            time,
            session: j.session.clone(),
            request,
            level,
            source,
            message,
        };
        if let Some(d) = j.disk.as_mut() {
            if let Err(err) = d.append(&line(&e)) {
                j.disk = None;
                j.disk_state = format!("disk error / {err}");
                eprintln!("DRUCKWERK journal: {}", j.disk_state);
            }
        }
        j.bytes += e.message.len();
        j.events.push_back(e);
        while j.events.len() > 100_000 || j.bytes > 32 * 1024 * 1024 {
            if let Some(e) = j.events.pop_front() {
                j.bytes -= e.message.len();
            } else {
                break;
            }
        }
    }
}
pub fn read(after: u64) -> serde_json::Value {
    init();
    let j = JOURNAL
        .get()
        .unwrap()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let first = j.events.front().map(|e| e.seq).unwrap_or(j.seq + 1);
    let reset = after > j.seq;
    let after = if reset { 0 } else { after };
    let events: Vec<&Event> = j
        .events
        .iter()
        .filter(|e| e.seq > after)
        .take(1000)
        .collect();
    let next = events.last().map(|e| e.seq).unwrap_or(after);
    serde_json::json!({"session":j.session,"disk":j.disk_state,"events":events,"next":next,"more":next<j.seq,"truncated":after.saturating_add(1)<first,"reset":reset})
}
pub fn export() -> Vec<u8> {
    init();
    let j = JOURNAL
        .get()
        .unwrap()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut out = Vec::new();
    for e in &j.events {
        out.extend(line(e));
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_jsonl() {
        let dir =
            std::env::temp_dir().join(format!("druckwerk-log-test-{}", rand::random::<u64>()));
        let mut d = Disk::new(dir.clone(), "test".into()).unwrap();
        let e = Event {
            seq: 1,
            time: "now".into(),
            session: "test".into(),
            request: Some(2),
            level: "info",
            source: "API",
            message: "one\ntwo".into(),
        };
        d.append(&line(&e)).unwrap();
        let data = fs::read_to_string(dir.join("druckwerk-test-0000.jsonl")).unwrap();
        assert_eq!(data.lines().count(), 1);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&data).unwrap()["message"],
            "one\ntwo"
        );
        drop(d);
        fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod rotation_tests {
    use super::*;
    #[test]
    fn retains_four_parts() {
        let dir =
            std::env::temp_dir().join(format!("druckwerk-rotation-test-{}", rand::random::<u64>()));
        let mut disk = Disk::new(dir.clone(), "rotation".into()).unwrap();
        for _ in 0..5 {
            disk.size = FILE_LIMIT;
            disk.append(b"{}\n").unwrap();
        }
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 4);
        assert!(!dir.join("druckwerk-rotation-0000.jsonl").exists());
        assert!(dir.join("druckwerk-rotation-0005.jsonl").exists());
        drop(disk);
        fs::remove_dir_all(dir).unwrap();
    }
}
