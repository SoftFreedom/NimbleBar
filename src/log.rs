//! `nimblebar.log` in the data folder. Lines go through a channel to a logging
//! thread, so the UI thread never waits on the disk. The file is created only
//! when the first line arrives. Errors are always written; trace lines (how
//! long a reveal or a hide took) only when `trace = 1`.
//!
//! The time on a line is seconds since the start; the date and time of the
//! start are in the `started` line. The file has a size limit: past
//! [`MOST`] bytes, the oldest lines go and the newest [`KEPT`] stay.

use std::fs::File;
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::time::Instant;

/// How large the file may get, in bytes.
const MOST: u64 = 2 * 1024 * 1024;
/// How much of its end stays when it is larger than that.
const KEPT: u64 = 1024 * 1024;

#[derive(Clone)]
pub struct Logger {
    tx: Option<Sender<String>>,
    trace: bool,
    start: Instant,
    run: String,
}

/// The file the logging thread writes, and how long it has become.
struct LogFile {
    path: PathBuf,
    run: String,
    most: u64,
    kept: u64,
    file: Option<File>,
    len: u64,
}

impl LogFile {
    fn write(&mut self, line: &str) {
        if self.file.is_none() {
            self.file = std::fs::OpenOptions::new().create(true).append(true).open(&self.path).ok();
            self.len = self.file.as_ref().and_then(|f| f.metadata().ok()).map_or(0, |m| m.len());
        }
        let Some(f) = self.file.as_mut() else { return };
        if writeln!(f, "{line}").is_ok() {
            self.len += line.len() as u64 + 1;
        }
        if self.len > self.most {
            // Closed first: the file is replaced, and the next line opens
            // the new one.
            self.file = None;
            if shorten(&self.path, self.kept, &self.run).is_err() {
                // Something else has the file. Go on in it, and try again
                // when as much has been added as would have stayed.
                self.file = std::fs::OpenOptions::new().create(true).append(true).open(&self.path).ok();
                self.len = self.most.saturating_sub(self.kept);
            }
        }
    }
}

/// Keep the whole lines in the last `kept` bytes of `path`, under a line that
/// says so. That line names the run, whose `started` line may be gone.
fn shorten(path: &Path, kept: u64, run: &str) -> std::io::Result<()> {
    let mut f = match File::open(path) {
        Ok(f) => f,
        // Deleted while NimbleBar runs: nothing to shorten.
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let len = f.metadata()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(kept)))?;
    let mut end = Vec::new();
    f.take(kept).read_to_end(&mut end)?;
    let first = end.iter().position(|b| *b == b'\n').map_or(end.len(), |i| i + 1);
    let mut out = format!("[log] older lines were removed here; the last start was: {run}\n").into_bytes();
    out.extend_from_slice(&end[first..]);
    crate::files::write_swapped(path, out)
}

impl Logger {
    pub fn disabled() -> Logger {
        Logger { tx: None, trace: false, start: Instant::now(), run: String::new() }
    }

    /// `run` says which build started and when, for the `started` line.
    pub fn open(path: PathBuf, trace: bool, run: String) -> Logger {
        let (tx, rx) = mpsc::channel::<String>();
        let mut file = LogFile { path, run: run.clone(), most: MOST, kept: KEPT, file: None, len: 0 };
        let spawned = std::thread::Builder::new().name("log".into()).stack_size(64 * 1024).spawn(move || {
            for line in rx {
                file.write(&line);
            }
        });
        Logger { tx: spawned.ok().map(|_| tx), trace, start: Instant::now(), run }
    }

    pub fn run(&self) -> &str {
        &self.run
    }

    pub fn tracing(&self) -> bool {
        self.trace
    }

    fn send(&self, kind: &str, msg: &str) {
        if let Some(tx) = &self.tx {
            let t = self.start.elapsed().as_secs_f64();
            let _ = tx.send(format!("[{t:>10.3}s] {kind} {msg}"));
        }
    }

    pub fn error(&self, msg: impl AsRef<str>) {
        self.send("error", msg.as_ref());
    }

    pub fn info(&self, msg: impl AsRef<str>) {
        self.send("info ", msg.as_ref());
    }

    pub fn trace(&self, msg: impl AsRef<str>) {
        if self.trace {
            self.send("trace", msg.as_ref());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log_in(name: &str) -> LogFile {
        let path = std::env::temp_dir().join(format!("nimblebar-log-{name}-{}.log", std::process::id()));
        let _ = std::fs::remove_file(&path);
        LogFile { path, run: "build x".into(), most: 1000, kept: 500, file: None, len: 0 }
    }

    #[test]
    fn the_file_stays_under_its_limit_and_keeps_the_newest_lines() {
        let mut log = log_in("limit");
        for i in 0..500 {
            log.write(&format!("line {i} ü"));
            assert!(std::fs::metadata(&log.path).unwrap().len() <= 1000);
        }
        let text = std::fs::read_to_string(&log.path).unwrap();
        let mut lines = text.lines();
        assert_eq!(lines.next(), Some("[log] older lines were removed here; the last start was: build x"));
        // Whole lines, none missing, up to the last one written.
        let kept: Vec<&str> = lines.collect();
        let from = 500 - kept.len();
        for (i, line) in kept.iter().enumerate() {
            assert_eq!(*line, format!("line {} ü", from + i));
        }
        assert!(kept.len() > 20);
        let _ = std::fs::remove_file(&log.path);
    }

    #[test]
    fn a_file_already_too_long_is_shortened() {
        let mut log = log_in("old");
        std::fs::write(&log.path, "old line\n".repeat(1000)).unwrap();
        log.write("new line");
        let text = std::fs::read_to_string(&log.path).unwrap();
        assert!(text.len() < 1000 && text.ends_with("old line\nnew line\n"), "{text}");
        let _ = std::fs::remove_file(&log.path);
    }

    #[test]
    fn one_line_longer_than_the_limit_doesnt_stay() {
        let mut log = log_in("long");
        log.write(&"x".repeat(5000));
        log.write("after");
        let text = std::fs::read_to_string(&log.path).unwrap();
        assert!(text.len() < 200 && text.ends_with("\nafter\n"), "{text}");
        let _ = std::fs::remove_file(&log.path);
    }
}
