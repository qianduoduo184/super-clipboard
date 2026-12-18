use std::fs::{self, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::sync::{mpsc, Arc, atomic::{AtomicU64, Ordering}};
use std::time::{Duration, Instant};

use chrono::{SecondsFormat, Utc};

static LOG_PATH: OnceLock<PathBuf> = OnceLock::new();
static LOG_LOCK: Mutex<()> = Mutex::new(());
static LOGGER: OnceLock<BufferedLogger> = OnceLock::new();

const MAX_LOG_BYTES: u64 = 10 * 1024 * 1024;
const LOG_GENERATIONS: usize = 3;

pub fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic_info| {
        error(format!("panic: {panic_info}"));
        flush();
        default_hook(panic_info);
    }));
}

pub fn init(app_data: &Path, custom_log_dir: Option<&str>) -> anyhow::Result<PathBuf> {
    if let Some(path) = LOG_PATH.get() {
        return Ok(path.clone());
    }
    let (logger, path, fallback) = start_logger(app_data, custom_log_dir)?;
    let _ = LOGGER.set(logger);
    let _ = LOG_PATH.set(path.clone());

    info("============================================================");
    info(format!(
        "super-clipboard starting version={} pid={}",
        env!("CARGO_PKG_VERSION"),
        std::process::id()
    ));
    info(format!("app_data_dir={}", app_data.display()));
    info(format!("log_path={}", path.display()));
    if let Some(message) = fallback {
        warn(message);
    }

    Ok(path)
}

pub fn validate_log_directory(value: &str) -> anyhow::Result<PathBuf> {
    let directory = PathBuf::from(value.trim());
    anyhow::ensure!(directory.is_absolute(), "日志目录必须为绝对路径");
    fs::create_dir_all(&directory)?;
    // Check the actual destination file as well as the directory permissions.
    OpenOptions::new().create(true).append(true).open(directory.join("super-clipboard.log"))?;
    Ok(directory)
}

fn start_logger(app_data: &Path, custom_log_dir: Option<&str>) -> anyhow::Result<(BufferedLogger, PathBuf, Option<String>)> {
    let custom = custom_log_dir.map(str::trim).filter(|value| !value.is_empty());
    let start = |directory: &Path| -> anyhow::Result<(BufferedLogger, PathBuf)> {
        fs::create_dir_all(directory)?;
        let path = directory.join("super-clipboard.log");
        Ok((BufferedLogger::start(path.clone(), MAX_LOG_BYTES, LOG_GENERATIONS)?, path))
    };
    let mut fallback = None;
    if let Some(value) = custom {
        match validate_log_directory(value).and_then(|directory| start(&directory)) {
            Ok((logger, path)) => return Ok((logger, path, None)),
            Err(error) => fallback = Some(format!("自定义日志目录不可用，已回退默认目录: {value}: {error:#}")),
        }
    }
    let (logger, path) = start(&app_data.join("logs"))?;
    Ok((logger, path, fallback))
}

pub fn log_path() -> Option<PathBuf> {
    LOG_PATH.get().cloned()
}

pub fn info(message: impl AsRef<str>) {
    write_line("INFO", message.as_ref());
}

pub fn warn(message: impl AsRef<str>) {
    write_line("WARN", message.as_ref());
}

pub fn error(message: impl AsRef<str>) {
    write_line("ERROR", message.as_ref());
}

fn write_line(level: &str, message: &str) {
    let timestamp = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    let line = format!("{timestamp} [{level}] {message}\n");
    if let Some(logger) = LOGGER.get() {
        logger.enqueue(level, line);
        return;
    }

    let Some(path) = LOG_PATH.get() else {
        eprint!("{line}");
        return;
    };

    let Ok(_guard) = LOG_LOCK.lock() else {
        eprint!("{line}");
        return;
    };

    write_line_to_path(path, line.as_bytes(), MAX_LOG_BYTES, LOG_GENERATIONS);
}

pub fn flush() -> bool {
    LOGGER.get().map(BufferedLogger::flush).unwrap_or(true)
}

enum LogCommand { Line(String, bool), Flush(mpsc::SyncSender<()>) }

struct BufferedLogger {
    sender: Option<mpsc::SyncSender<LogCommand>>,
    worker: Option<std::thread::JoinHandle<()>>,
    dropped: Arc<AtomicU64>,
}

impl BufferedLogger {
    fn start(path: PathBuf, max_bytes: u64, generations: usize) -> std::io::Result<Self> {
        let mut writer = BufferedLogFile::new(path, max_bytes, generations)?;
        let (sender, receiver) = mpsc::sync_channel(1024);
        let dropped = Arc::new(AtomicU64::new(0));
        let worker_dropped = dropped.clone();
        let worker = std::thread::Builder::new().name("diagnostic-log".into()).spawn(move || {
            let mut flush_deadline: Option<Instant> = None;
            loop {
                let command = match flush_deadline {
                    Some(deadline) => receiver.recv_timeout(deadline.saturating_duration_since(Instant::now())),
                    None => receiver.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected),
                };
                let lost = worker_dropped.swap(0, Ordering::Relaxed);
                if lost > 0 {
                    let _ = writer.write_line(format!("{} [WARN] diagnostics: dropped {lost} INFO messages while log queue was full\n", Utc::now().to_rfc3339()).as_bytes());
                    flush_deadline.get_or_insert_with(|| Instant::now() + Duration::from_millis(100));
                }
                match command {
                    Ok(LogCommand::Line(line, important)) => {
                        if let Err(error) = writer.write_line(line.as_bytes()) { eprintln!("diagnostics: {error}\n{line}"); }
                        if important { let _ = writer.flush(); flush_deadline = None; }
                        else {flush_deadline.get_or_insert_with(|| Instant::now() + Duration::from_millis(100));}
                    }
                    Ok(LogCommand::Flush(reply)) => {
                        if writer.flush().is_ok() { let _ = reply.send(()); }
                        flush_deadline = None;
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => { let _ = writer.flush(); break; }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
                if flush_deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                    if let Err(error) = writer.flush() { eprintln!("diagnostics: log flush failed: {error}"); }
                    flush_deadline = None;
                }
            }
        })?;
        Ok(Self {sender: Some(sender), worker: Some(worker), dropped})
    }

    fn enqueue(&self, level: &str, line: String) {
        let sender = self.sender.as_ref().expect("live logger");
        if level == "INFO" {
            match sender.try_send(LogCommand::Line(line, false)) {
                Ok(()) => {},
                Err(mpsc::TrySendError::Full(_)) => { self.dropped.fetch_add(1, Ordering::Relaxed); },
                Err(mpsc::TrySendError::Disconnected(LogCommand::Line(line, _))) => eprint!("{line}"),
                _ => {},
            }
        } else if let Err(error) = sender.send(LogCommand::Line(line, true)) {
            if let LogCommand::Line(line, _) = error.0 { eprint!("{line}"); }
        }
    }

    fn flush(&self) -> bool {
        let (reply, response) = mpsc::sync_channel(1);
        let mut command = LogCommand::Flush(reply);
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match self.sender.as_ref().expect("live logger").try_send(command) {
                Ok(()) => break,
                Err(mpsc::TrySendError::Full(next)) if Instant::now() < deadline => { command = next; std::thread::sleep(Duration::from_millis(1)); },
                Err(_) => return false,
            }
        }
        response.recv_timeout(deadline.saturating_duration_since(Instant::now())).is_ok()
    }
}

impl Drop for BufferedLogger {
    fn drop(&mut self) {
        self.sender.take();
        if let Some(worker) = self.worker.take() { let _ = worker.join(); }
    }
}

struct BufferedLogFile {
    path: PathBuf,
    writer: Option<BufWriter<std::fs::File>>,
    length: u64,
    max_bytes: u64,
    generations: usize,
}

impl BufferedLogFile {
    fn new(path: PathBuf, max_bytes: u64, generations: usize) -> std::io::Result<Self> {
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let length = file.metadata()?.len();
        Ok(Self {path, writer: Some(BufWriter::with_capacity(64 * 1024, file)), length, max_bytes, generations})
    }
    fn write_line(&mut self, line: &[u8]) -> std::io::Result<()> {
        if self.length.saturating_add(line.len() as u64) > self.max_bytes {
            self.flush()?;
            self.writer.take();
            rotate_logs(&self.path, self.generations)?;
            let file = OpenOptions::new().create(true).append(true).open(&self.path)?;
            self.length = file.metadata()?.len();
            self.writer = Some(BufWriter::with_capacity(64 * 1024, file));
        }
        if self.writer.is_none() {
            let file = OpenOptions::new().create(true).append(true).open(&self.path)?;
            self.length = file.metadata()?.len();
            self.writer = Some(BufWriter::with_capacity(64 * 1024, file));
        }
        self.writer.as_mut().expect("open log").write_all(line)?;
        self.length = self.length.saturating_add(line.len() as u64);
        Ok(())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        match &mut self.writer { Some(writer) => writer.flush(), None => Ok(()) }
    }
}

fn write_line_to_path(path: &Path, line: &[u8], max_bytes: u64, generations: usize) {
    if let Err(error) = try_write_line_to_path(path, line, max_bytes, generations) {
        eprintln!("diagnostics: failed to write {}: {error}", path.display());
        eprint!("{}", String::from_utf8_lossy(line));
    }
}

fn try_write_line_to_path(
    path: &Path,
    line: &[u8],
    max_bytes: u64,
    generations: usize,
) -> std::io::Result<()> {
    match fs::metadata(path) {
        Ok(metadata) if metadata.len().saturating_add(line.len() as u64) > max_bytes => {
            rotate_logs(path, generations)?;
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }

    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(line)
}

fn rotate_logs(path: &Path, generations: usize) -> std::io::Result<()> {
    if generations == 0 {
        return match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        };
    }

    remove_if_exists(&generation_path(path, generations))?;
    for generation in (1..generations).rev() {
        let source = generation_path(path, generation);
        let target = generation_path(path, generation + 1);
        rename_if_exists(&source, &target)?;
    }
    rename_if_exists(path, &generation_path(path, 1))
}

fn rename_if_exists(source: &Path, target: &Path) -> std::io::Result<()> {
    match fs::rename(source, target) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn remove_if_exists(path: &Path) -> std::io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn generation_path(path: &Path, generation: usize) -> PathBuf {
    let mut value = path.as_os_str().to_os_string();
    value.push(format!(".{generation}"));
    PathBuf::from(value)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{generation_path, write_line_to_path, MAX_LOG_BYTES};

    #[test]
    fn startup_uses_custom_log_directory_and_writes_there() {
        let root = std::env::temp_dir().join(format!("clipboard-log-path-{}", uuid::Uuid::new_v4()));
        let custom = root.join("自定义 日志");
        let (logger, path, fallback) = super::start_logger(&root.join("data"), Some(custom.to_str().unwrap())).unwrap();
        assert_eq!(path, custom.join("super-clipboard.log"));
        assert!(fallback.is_none());
        logger.enqueue("WARN", "custom destination\n".into());
        assert!(logger.flush());
        drop(logger);
        assert!(fs::read_to_string(&path).unwrap().contains("custom destination"));
        assert!(!root.join("data/logs").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn invalid_custom_log_directory_falls_back_without_losing_diagnostics() {
        let root = std::env::temp_dir().join(format!("clipboard-log-fallback-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let occupied = root.join("not-a-directory");
        fs::write(&occupied, b"keep").unwrap();
        for custom in [Some(occupied.to_str().unwrap()), Some("relative-path"), None, Some("  ")] {
            let (logger, path, fallback) = super::start_logger(&root, custom).unwrap();
            assert_eq!(path, root.join("logs/super-clipboard.log"));
            assert_eq!(fallback.is_some(), custom.is_some_and(|value| !value.trim().is_empty()));
            logger.enqueue("WARN", "fallback destination\n".into());
            assert!(logger.flush());
            drop(logger);
            assert!(fs::read_to_string(&path).unwrap().contains("fallback destination"));
        }
        assert_eq!(fs::read(&occupied).unwrap(), b"keep");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn logger_flush_barrier_preserves_order_and_rotation() {
        let root = temp_dir("buffered");
        fs::create_dir_all(&root).unwrap();
        let path = root.join("app.log");
        let logger = super::BufferedLogger::start(path.clone(), 1024, 3).unwrap();
        for i in 0..20 { logger.enqueue("INFO", format!("line-{i}\n")); }
        assert!(logger.flush());
        assert_eq!(fs::read_to_string(&path).unwrap(), (0..20).map(|i| format!("line-{i}\n")).collect::<String>());
        drop(logger);
        let mut writer = super::BufferedLogFile::new(path.clone(), 1024, 3).unwrap();
        writer.write_line(&vec![b'x'; 1024]).unwrap();
        writer.flush().unwrap();
        assert!(generation_path(&path, 1).is_file());
        assert_eq!(fs::metadata(&path).unwrap().len(), 1024);
        drop(writer);
        fs::remove_dir_all(root).unwrap();
    }

    fn temp_dir(label: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "super-clipboard-diagnostics-{label}-{}",
            uuid::Uuid::new_v4()
        ))
    }

    #[test]
    fn appends_below_rotation_threshold() {
        let root = temp_dir("append");
        fs::create_dir_all(&root).expect("root");
        let path = root.join("app.log");

        write_line_to_path(&path, b"first\n", MAX_LOG_BYTES, 3);
        write_line_to_path(&path, b"second\n", MAX_LOG_BYTES, 3);

        assert_eq!(fs::read(&path).expect("log"), b"first\nsecond\n");
        assert!(!generation_path(&path, 1).exists());
        fs::remove_dir_all(root).expect("cleanup");
    }

    #[test]
    fn rotates_a_log_at_ten_mib_before_append() {
        let root = temp_dir("threshold");
        fs::create_dir_all(&root).expect("root");
        let path = root.join("app.log");
        fs::File::create(&path)
            .expect("log")
            .set_len(MAX_LOG_BYTES)
            .expect("sparse threshold log");

        write_line_to_path(&path, b"next\n", MAX_LOG_BYTES, 3);

        assert_eq!(fs::read(&path).expect("new log"), b"next\n");
        assert_eq!(
            fs::metadata(generation_path(&path, 1))
                .expect("rotated log")
                .len(),
            MAX_LOG_BYTES
        );
        fs::remove_dir_all(root).expect("cleanup");
    }

    #[test]
    fn rotation_keeps_three_ordered_generations_and_deletes_the_oldest() {
        let root = temp_dir("generations");
        fs::create_dir_all(&root).expect("root");
        let path = root.join("app.log");
        fs::write(&path, b"current").expect("current");
        fs::write(generation_path(&path, 1), b"one").expect("one");
        fs::write(generation_path(&path, 2), b"two").expect("two");
        fs::write(generation_path(&path, 3), b"three").expect("three");

        write_line_to_path(&path, b"new", 1, 3);

        assert_eq!(fs::read(&path).expect("new current"), b"new");
        assert_eq!(
            fs::read(generation_path(&path, 1)).expect("one"),
            b"current"
        );
        assert_eq!(fs::read(generation_path(&path, 2)).expect("two"), b"one");
        assert_eq!(fs::read(generation_path(&path, 3)).expect("three"), b"two");
        fs::remove_dir_all(root).expect("cleanup");
    }

    #[test]
    fn write_or_rotation_failure_does_not_panic() {
        let root = temp_dir("failure");
        fs::create_dir_all(&root).expect("root");
        let invalid_path = root.join("missing-parent").join("app.log");

        write_line_to_path(&invalid_path, b"line\n", 1, 3);

        assert!(!invalid_path.exists());
        fs::remove_dir_all(root).expect("cleanup");
    }
}
