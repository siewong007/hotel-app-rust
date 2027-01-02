use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

const LOG_RETENTION_DAYS: i64 = 14;

fn format_log_filename(date: chrono::NaiveDate) -> String {
    format!("desktop-{}.log", date.format("%Y-%m-%d"))
}

fn parse_log_filename_date(name: &str) -> Option<chrono::NaiveDate> {
    let date_part = name.strip_prefix("desktop-")?.strip_suffix(".log")?;
    chrono::NaiveDate::parse_from_str(date_part, "%Y-%m-%d").ok()
}

fn open_log_file(path: &Path) -> Result<File, std::io::Error> {
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(file)
}

fn prune_old_logs(log_dir: &Path, today: chrono::NaiveDate, keep_days: i64) -> usize {
    let Ok(entries) = std::fs::read_dir(log_dir) else {
        return 0;
    };
    let cutoff = today - chrono::Duration::days(keep_days);
    let mut removed = 0usize;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if let Some(date) = parse_log_filename_date(name_str)
            && date < cutoff
            && std::fs::remove_file(entry.path()).is_ok()
        {
            removed += 1;
        }
    }
    removed
}

struct DesktopLogWriter {
    log_dir: PathBuf,
    current_date: chrono::NaiveDate,
    file: Option<File>,
}

impl DesktopLogWriter {
    fn new() -> (Self, Option<PathBuf>) {
        Self::new_at(
            crate::get_data_directory().join("logs"),
            chrono::Local::now().date_naive(),
        )
    }

    fn new_at(log_dir: PathBuf, today: chrono::NaiveDate) -> (Self, Option<PathBuf>) {
        let _ = std::fs::create_dir_all(&log_dir);
        prune_old_logs(&log_dir, today, LOG_RETENTION_DAYS);

        let file_path = log_dir.join(format_log_filename(today));
        let file = match open_log_file(&file_path) {
            Ok(file) => Some(file),
            Err(err) => {
                eprintln!(
                    "warning: could not open desktop log file {}: {}",
                    file_path.display(),
                    err
                );
                None
            }
        };

        let active_path = file.as_ref().map(|_| file_path);
        (
            Self {
                log_dir,
                current_date: today,
                file,
            },
            active_path,
        )
    }

    fn rotate_if_needed(&mut self, today: chrono::NaiveDate) {
        if today == self.current_date && self.file.is_some() {
            return;
        }
        self.current_date = today;
        prune_old_logs(&self.log_dir, today, LOG_RETENTION_DAYS);
        let file_path = self.log_dir.join(format_log_filename(today));
        self.file = open_log_file(&file_path).ok();
    }
}

impl Write for DesktopLogWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let _ = std::io::stderr().write_all(buf);
        self.rotate_if_needed(chrono::Local::now().date_naive());

        if let Some(file) = &mut self.file
            && let Err(err) = file.write_all(buf)
        {
            eprintln!("warning: failed to write desktop log file: {}", err);
            self.file = None;
        }

        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        let _ = std::io::stderr().flush();

        if let Some(file) = &mut self.file {
            let _ = file.flush();
        }

        Ok(())
    }
}

pub fn init_logging() {
    let (writer, log_file_path) = DesktopLogWriter::new();
    let mut builder =
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"));

    builder
        .format_timestamp_millis()
        .target(env_logger::Target::Pipe(Box::new(writer)));

    if let Err(err) = builder.try_init() {
        eprintln!("warning: desktop logger already initialized: {}", err);
        return;
    }

    if let Some(path) = log_file_path {
        log::info!("Desktop log file: {}", path.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn rolls_over_by_date_and_prunes_logs_older_than_14_days() {
        let dir = std::env::temp_dir().join(format!(
            "hotel-desktop-log-test-{}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");

        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 6).expect("valid date");
        let stale = dir.join(format_log_filename(today - chrono::Duration::days(15)));
        let recent = dir.join(format_log_filename(today - chrono::Duration::days(10)));
        std::fs::write(&stale, b"old").expect("write stale");
        std::fs::write(&recent, b"keep").expect("write recent");

        let (mut writer, path) = DesktopLogWriter::new_at(dir.clone(), today);
        assert_eq!(path, Some(dir.join("desktop-2026-12-06.log")));
        assert!(!stale.exists(), "15-day-old log should be pruned");
        assert!(recent.exists(), "10-day-old log should remain");

        let next_day = today + chrono::Duration::days(1);
        writer.rotate_if_needed(next_day);
        // Check the rotated file before writing: `write` re-rotates to the real
        // wall-clock date, which (once that date is >14 days past 2026-12-07)
        // prunes desktop-2026-12-07.log and made this test fail from late Dec 2026.
        assert!(dir.join("desktop-2026-12-07.log").exists());
        writer.write_all(b"hello next day\n").ok();

        let _ = std::fs::remove_dir_all(&dir);
    }
}
