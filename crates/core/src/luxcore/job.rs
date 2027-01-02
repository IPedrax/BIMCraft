//! One background LuxCore job: process, progress, timeout, cancellation and writing the result.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Weak;
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender};
use std::time::{Duration, Instant};

use super::{JobError, JobsShared, State, lock};

pub(crate) struct Worker {
    pub shared: Weak<JobsShared>,
    pub job: String,
    pub binary: PathBuf,
    pub temp: PathBuf,
    pub output: PathBuf,
    pub width: u32,
    pub height: u32,
    pub timeout: Duration,
    pub keep_temp: bool,
}

pub(crate) fn spawn(worker: Worker) -> std::io::Result<()> {
    let name = format!("luxcore-{}", worker.job);
    std::thread::Builder::new().name(name).spawn(move || run(worker)).map(|_| ())
}

#[derive(Default)]
struct Tail {
    text: String,
}

impl Tail {
    fn push(&mut self, line: &str) {
        const LIMIT: usize = 64 * 1024;
        if self.text.len() + line.len() + 1 > LIMIT {
            let keep_from = self.text.len() + line.len() + 1 - LIMIT;
            let mut cut = keep_from.min(self.text.len());
            while cut < self.text.len() && !self.text.is_char_boundary(cut) {
                cut += 1;
            }
            self.text.drain(..cut);
        }
        self.text.push_str(line);
        self.text.push('\n');
    }

    fn last_lines(&self, n: usize, max_chars: usize) -> String {
        let lines: Vec<&str> = self.text.lines().rev().take(n).collect();
        let mut text: String = lines.into_iter().rev().collect::<Vec<_>>().join("\n");
        if text.chars().count() > max_chars {
            let cut = text.char_indices().nth(max_chars).map(|(i, _)| i).unwrap_or(text.len());
            text.truncate(cut);
            text.push('…');
        }
        text
    }
}

fn first_u32(text: &str) -> Option<u32> {
    let start = text.find(|c: char| c.is_ascii_digit())?;
    let end = text[start..].find(|c: char| !c.is_ascii_digit()).map_or(text.len(), |n| start + n);
    text[start..end].parse().ok()
}

fn last_u32(text: &str) -> Option<u32> {
    let end = text.rfind(|c: char| c.is_ascii_digit())? + 1;
    let start = text[..end].rfind(|c: char| !c.is_ascii_digit()).map_or(0, |i| i + 1);
    text[start..end].parse().ok()
}

fn parse_samples(line: &str) -> Option<(u32, u32)> {
    let lower = line.to_ascii_lowercase();
    let mut search = 0;
    while let Some(rel) = lower[search..].find("samples") {
        let at = search + rel;
        let rest = &line[at + "samples".len()..];
        if let Some(slash) = rest.find('/')
            && let Some(done) = last_u32(&rest[..slash])
            && let Some(total) = first_u32(&rest[slash + 1..])
            && total > 0
        {
            return Some((done, total));
        }
        search = at + "samples".len();
        if search >= lower.len() {
            break;
        }
    }
    None
}

fn update_progress(shared: &JobsShared, job: &str, line: &str) {
    let lower = line.to_ascii_lowercase();
    let samples = parse_samples(line);
    let denoise = lower.contains("denois") || lower.contains("oidn");
    let mut reg = lock(shared);
    let Some(rec) = reg.jobs.get_mut(job) else { return };
    if rec.state.active() && !rec.cancel_requested {
        if let Some((done, total)) = samples {
            let p = (f64::from(done.min(total)) / f64::from(total)).clamp(0.0, 1.0);
            rec.progress = rec.progress.max(p);
            rec.samples_done = Some(done);
            rec.samples_total = Some(total);
            if !denoise {
                rec.phase = "rendering";
            }
        }
        if denoise {
            rec.phase = "denoising";
        }
    }
}

fn spawn_reader<R: Read + Send + 'static>(pipe: R, tx: SyncSender<String>) {
    let _ = std::thread::Builder::new().name("luxcore-output".into()).spawn(move || {
        let mut reader = BufReader::new(pipe);
        let mut bytes = Vec::new();
        loop {
            bytes.clear();
            match reader.read_until(b'\n', &mut bytes) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    if bytes.len() > 64 * 1024 {
                        bytes.truncate(64 * 1024);
                    }
                    let line = String::from_utf8_lossy(&bytes);
                    let line = line.trim_end_matches(['\r', '\n']);
                    if tx.send(line.to_string()).is_err() {
                        break;
                    }
                }
            }
        }
    });
}

fn png_size(path: &Path) -> Option<(u32, u32, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() < 24 {
        return None;
    }
    let mut file = std::fs::File::open(path).ok()?;
    let mut header = [0u8; 24];
    file.read_exact(&mut header).ok()?;
    if &header[..8] != b"\x89PNG\r\n\x1a\n" || &header[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes([header[16], header[17], header[18], header[19]]);
    let height = u32::from_be_bytes([header[20], header[21], header[22], header[23]]);
    Some((width, height, meta.len()))
}

fn install_result(temp: &Path, output: &Path) -> Result<(), String> {
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let source = temp.join("result.png");
    let mut partial = output.as_os_str().to_os_string();
    partial.push(".part");
    let partial = PathBuf::from(partial);
    if let Err(e) = std::fs::copy(&source, &partial) {
        let _ = std::fs::remove_file(&partial);
        return Err(format!("can't write {}: {e}", partial.display()));
    }
    if let Err(first) = std::fs::rename(&partial, output) {
        // Windows won't replace an existing file by rename; remove and retry so no partial survives.
        if output.exists() && std::fs::remove_file(output).is_ok() {
            if let Err(e) = std::fs::rename(&partial, output) {
                let _ = std::fs::remove_file(&partial);
                return Err(format!("can't move the result to {}: {e}", output.display()));
            }
        } else {
            let _ = std::fs::remove_file(&partial);
            return Err(format!("can't move the result to {}: {first}", output.display()));
        }
    }
    Ok(())
}

fn cleanup(worker: &Worker) {
    if !worker.keep_temp {
        let _ = std::fs::remove_dir_all(&worker.temp);
    } else if !worker.temp.as_os_str().is_empty() {
        log::info!("LuxCore job {} kept temporary files in {}", worker.job, worker.temp.display());
    }
}

fn finish(shared: &JobsShared, worker: &Worker, state: State, phase: &'static str, error: Option<JobError>) {
    if !worker.keep_temp {
        let _ = std::fs::remove_dir_all(&worker.temp);
    } else {
        log::info!("LuxCore job {} kept temporary files in {}", worker.job, worker.temp.display());
    }
    let mut reg = lock(shared);
    if let Some(rec) = reg.jobs.get_mut(&worker.job) {
        let elapsed_ms = rec.started.elapsed().as_millis();
        match &error {
            Some(e) => log::warn!("LuxCore job {} {} ({elapsed_ms} ms): {}: {}", worker.job, state.as_str(), e.code, e.message),
            None => log::info!("LuxCore job {} {} ({elapsed_ms} ms, image {})", worker.job, state.as_str(), worker.output.display()),
        }
        rec.state = state;
        rec.phase = phase;
        rec.error = error;
        rec.finished = Some(Instant::now());
        rec.cleanup_done = true;
        rec.pid = None;
        if state == State::Done {
            rec.progress = 1.0;
            if let Some(total) = rec.samples_total {
                rec.samples_done = Some(total);
            }
        }
    }
    shared.done.notify_all();
}

fn finish_job(worker: &Worker, state: State, phase: &'static str, error: Option<JobError>) {
    if let Some(shared) = worker.shared.upgrade() {
        finish(&shared, worker, state, phase, error);
    } else {
        cleanup(worker);
    }
}

fn cancelled(worker: &Worker) -> bool {
    let Some(shared) = worker.shared.upgrade() else { return true };
    let reg = lock(&shared);
    reg.jobs.get(&worker.job).is_none_or(|r| r.cancel_requested || r.state == State::Cancelled)
}

fn run(worker: Worker) {
    if worker.shared.upgrade().is_none() {
        cleanup(&worker);
        return;
    }
    let mut command = Command::new(&worker.binary);
    command.arg("scene.cfg").current_dir(&worker.temp).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child: Child = match command.spawn() {
        Ok(child) => child,
        Err(e) => {
            finish_job(
                &worker,
                State::Failed,
                "failed",
                Some(JobError { code: "luxcore_start_failed".into(), message: format!("couldn't start {}: {e}", worker.binary.display()) }),
            );
            return;
        }
    };
    let pid = child.id();
    let Some(shared) = worker.shared.upgrade() else {
        super::kill_tree(pid);
        let _ = child.wait();
        cleanup(&worker);
        return;
    };
    {
        let mut reg = lock(&shared);
        if let Some(rec) = reg.jobs.get_mut(&worker.job) {
            if rec.cancel_requested {
                super::kill_tree(pid);
            } else {
                rec.pid = Some(pid);
                rec.state = State::Running;
                rec.phase = "rendering";
            }
        }
    }
    drop(shared);
    let (tx, rx) = mpsc::sync_channel::<String>(256);
    if let Some(stdout) = child.stdout.take() {
        spawn_reader(stdout, tx.clone());
    }
    if let Some(stderr) = child.stderr.take() {
        spawn_reader(stderr, tx.clone());
    }
    drop(tx);

    let mut tail = Tail::default();
    let mut timed_out = false;
    let mut cancelled_by_user = false;
    let started = Instant::now();
    let status = loop {
        if worker.shared.strong_count() == 0 {
            super::kill_tree(pid);
            let _ = child.wait();
            cleanup(&worker);
            return;
        }
        if cancelled(&worker) && !cancelled_by_user {
            cancelled_by_user = true;
            super::kill_tree(pid);
        }
        if !timed_out && started.elapsed() >= worker.timeout {
            timed_out = true;
            super::kill_tree(pid);
        }

        let drain_until = Instant::now() + Duration::from_millis(30);
        loop {
            let left = drain_until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            match rx.recv_timeout(left) {
                Ok(line) => {
                    tail.push(&line);
                    if let Some(shared) = worker.shared.upgrade() {
                        update_progress(&shared, &worker.job, &line);
                    }
                }
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break,
            }
        }
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {}
            Err(_) => {
                super::kill_tree(pid);
                let _ = child.wait();
                break None;
            }
        }
    };

    // Drain what the reader threads have left once the pipes close.
    let deadline = Instant::now() + Duration::from_millis(150);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        match rx.recv_timeout(left) {
            Ok(line) => {
                tail.push(&line);
                if let Some(shared) = worker.shared.upgrade() {
                    update_progress(&shared, &worker.job, &line);
                }
            }
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break,
        }
    }

    if cancelled_by_user || cancelled(&worker) {
        finish_job(&worker, State::Cancelled, "cancelled", None);
        return;
    }
    if timed_out {
        finish_job(
            &worker,
            State::Failed,
            "failed",
            Some(JobError { code: "timeout".into(), message: format!("LuxCore render exceeded {} seconds", worker.timeout.as_secs()) }),
        );
        return;
    }
    let status = match status {
        Some(s) => s,
        None => {
            finish_job(
                &worker,
                State::Failed,
                "failed",
                Some(JobError { code: "luxcore_failed".into(), message: "LuxCore ended without an exit status".into() }),
            );
            return;
        }
    };
    if !status.success() {
        let last = tail.last_lines(10, 2000);
        let how = match status.code() {
            Some(code) => format!("exited with code {code}"),
            None => "was terminated by a signal".to_string(),
        };
        let message = if last.is_empty() { format!("LuxCore {how}") } else { format!("LuxCore {how}: {last}") };
        finish_job(
            &worker,
            State::Failed,
            "failed",
            Some(JobError { code: "luxcore_failed".into(), message: message.replace(['\r', '\n'], " ") }),
        );
        return;
    }

    if let Some(shared) = worker.shared.upgrade() {
        let mut reg = lock(&shared);
        if let Some(rec) = reg.jobs.get_mut(&worker.job)
            && rec.state.active()
        {
            rec.phase = "writing";
        }
    }
    let result = worker.temp.join("result.png");
    match png_size(&result) {
        Some((w, h, size)) if w == worker.width && h == worker.height && size > 0 => {}
        Some((w, h, size)) => {
            finish_job(
                &worker,
                State::Failed,
                "failed",
                Some(JobError {
                    code: "luxcore_failed".into(),
                    message: format!("LuxCore wrote a {w}x{h} PNG ({size} bytes), not {}x{}", worker.width, worker.height),
                }),
            );
            return;
        }
        None => {
            let last = tail.last_lines(6, 1000);
            let message = if last.is_empty() {
                "LuxCore finished without writing a PNG".to_string()
            } else {
                format!("LuxCore finished without writing a PNG: {}", last.replace(['\r', '\n'], " "))
            };
            finish_job(&worker, State::Failed, "failed", Some(JobError { code: "luxcore_failed".into(), message }));
            return;
        }
    }
    if let Err(e) = install_result(&worker.temp, &worker.output) {
        finish_job(&worker, State::Failed, "failed", Some(JobError { code: "write_failed".into(), message: e }));
        return;
    }
    finish_job(&worker, State::Done, "done", None);
}
