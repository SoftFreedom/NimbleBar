//! Commands the user names in `nimblebar.ini` (battery scripts, "Send to
//! phone", and the `[commands]` menu): run through `cmd /c` with no window,
//! from the folder with `nimblebar.exe`, in a job object, with a time limit
//! after which the job is ended with everything it started. A command that
//! ends in time may leave a program running: that one is left alone and not
//! waited for. Never on the UI thread; a command that fails or hangs costs
//! only itself.

use std::io::Read;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW, TerminateJobObject};
use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// The most output that is kept.
const MAX_OUTPUT: usize = 64 * 1024;
/// How long to wait, once the command has ended, for the rest of its output.
/// What it printed is in the pipe by then. The pipe itself closes only when
/// every program that inherited it has ended, which may be never.
const DRAIN: Duration = Duration::from_secs(1);

pub struct Outcome {
    /// What it printed (at most 64 KB).
    pub output: String,
    /// Its exit code, or None if it was stopped for taking too long.
    pub code: Option<u32>,
}

/// Run `line` and wait up to `limit_ms` for it. `env` is added to its
/// environment. Err if it couldn't start.
pub fn run(line: &str, limit_ms: u32, env: &[(&str, String)]) -> Result<Outcome, String> {
    run_with(line, limit_ms, env, true)
}

/// [`run`], with its output thrown away unless `keep_output`.
fn run_with(line: &str, limit_ms: u32, env: &[(&str, String)], keep_output: bool) -> Result<Outcome, String> {
    let mut cmd = std::process::Command::new("cmd.exe");
    cmd.raw_arg("/d /c ")
        .raw_arg(line)
        .current_dir(super::util::exe_dir())
        .stdin(std::process::Stdio::null())
        .stdout(if keep_output { std::process::Stdio::piped() } else { std::process::Stdio::null() })
        .stderr(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let job = unsafe { CreateJobObjectW(None, PCWSTR::null()) }.ok();
    let process = HANDLE(child.as_raw_handle());
    if let Some(j) = job {
        unsafe {
            let _ = AssignProcessToJobObject(j, process);
        }
    }
    // Read on a side thread so a chatty command can't fill the pipe and stall.
    // It drops `ended` at the end of the output, which ends the wait below.
    let text = Arc::new(Mutex::new(Vec::new()));
    let (ended, wait_for_end) = mpsc::channel::<()>();
    if let Some(mut out) = child.stdout.take() {
        let text = text.clone();
        let _ = std::thread::Builder::new().stack_size(64 * 1024).spawn(move || {
            let _ended = ended;
            let mut part = [0u8; 4096];
            let mut kept = 0;
            while kept < MAX_OUTPUT {
                let n = match out.read(&mut part[..(MAX_OUTPUT - kept).min(4096)]) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                let Ok(mut t) = text.lock() else { break };
                t.extend_from_slice(&part[..n]);
                kept += n;
            }
        });
    } else {
        drop(ended);
    }
    let finished = unsafe { WaitForSingleObject(process, limit_ms) }.0 == 0;
    let mut code = None;
    if finished {
        let mut c = 0u32;
        if unsafe { GetExitCodeProcess(process, &mut c) }.is_ok() {
            code = Some(c);
        }
    } else {
        unsafe {
            if let Some(j) = job {
                let _ = TerminateJobObject(j, 1);
            }
        }
        let _ = child.kill();
    }
    let _ = child.wait();
    if let Some(j) = job {
        unsafe {
            let _ = CloseHandle(j);
        }
    }
    let _ = wait_for_end.recv_timeout(DRAIN);
    let output = text.lock().map(|t| String::from_utf8_lossy(&t).into_owned()).unwrap_or_default();
    Ok(Outcome { output, code })
}

/// Run `line` on a thread of its own and note how it went in the log.
pub fn spawn(what: String, line: String, limit_ms: u32, env: Vec<(&'static str, String)>) {
    let _ = std::thread::Builder::new().stack_size(128 * 1024).spawn(move || {
        let log = |m: String| {
            if let Some(l) = super::util::LOG.get() {
                l.info(m);
            }
        };
        match run_with(&line, limit_ms, &env, false) {
            Ok(Outcome { code: Some(0), .. }) => log(format!("{what}: done")),
            Ok(Outcome { code: Some(c), .. }) => log(format!("{what}: the command ended with code {c}")),
            Ok(Outcome { code: None, .. }) => {
                log(format!("{what}: the command took over {} s and was stopped", limit_ms / 1000))
            }
            Err(e) => log(format!("{what}: couldn't start the command: {e}")),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn a_program_left_running_does_not_hold_up_the_command() {
        let at = Instant::now();
        let o = run("echo Mouse: 42& start /b ping -n 12 127.0.0.1", 10_000, &[]).unwrap();
        assert!(at.elapsed() < Duration::from_secs(8), "waited for the program it left running");
        assert_eq!(o.code, Some(0));
        assert!(o.output.contains("Mouse: 42"), "{:?}", o.output);
    }

    #[test]
    fn a_command_that_hangs_is_stopped_with_what_it_printed_kept() {
        let at = Instant::now();
        let o = run("echo Mouse: 42& ping -n 30 127.0.0.1", 1_500, &[]).unwrap();
        assert!(at.elapsed() < Duration::from_secs(10));
        assert_eq!(o.code, None);
        assert!(o.output.contains("Mouse: 42"), "{:?}", o.output);
    }

    #[test]
    fn long_output_is_cut_and_does_not_stall_the_command() {
        let o = run("for /l %i in (1,1,3000) do @echo 0123456789012345678901234567890123456789", 30_000, &[]).unwrap();
        assert!(o.code.is_some());
        assert_eq!(o.output.len(), MAX_OUTPUT);
    }
}
