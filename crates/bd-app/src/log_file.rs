//! The log file. Each run starts a new one and keeps the one before as
//! `beardictate.log.1`; so does a log that reaches [`MAX`], mid-run. A run
//! can last for weeks, and what goes wrong in it (a microphone that won't
//! come back) can log all that time. The two together never hold more than
//! twice that, whatever an earlier version left.
//!
//! Another program may hold a log open. Linux doesn't mind; Windows then
//! refuses to move it, so it's copied and emptied instead. If it can't even
//! be emptied, nothing is written to it until it can.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

/// How large the log gets: about 50,000 lines.
pub const MAX: u64 = 5 * 1024 * 1024;

pub struct LogFile {
    path: PathBuf,
    max: u64,
    /// `None` while it can't be written.
    file: Option<File>,
    /// How much has been written to it. Without a file it goes on counting,
    /// so a full log is tried again after a while.
    size: u64,
}

impl LogFile {
    /// Starts a new log at `path`, of at most `max` bytes.
    pub fn open(path: PathBuf, max: u64) -> Self {
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let mut log = Self { path, max, file: None, size: 0 };
        log.start_new();
        log
    }

    /// Writes one line (or several), whole.
    pub fn write(&mut self, lines: &[u8]) {
        let len = lines.len() as u64;
        if self.size > 0 && self.size + len > self.max {
            self.start_new();
        }
        if let Some(file) = self.file.as_mut() {
            let _ = file.write_all(lines);
        }
        self.size += len;
    }

    /// Keeps the log as the previous one, and starts anew.
    fn start_new(&mut self) {
        // Windows moves no file we hold open ourselves.
        self.file = None;
        self.keep();
        self.file = File::create(&self.path).ok();
        self.size = match self.file {
            Some(_) => 0,
            // Tried again a little later.
            None => self.max - self.max / 16,
        };
    }

    fn keep(&self) {
        let previous = self.path.with_extension("log.1");
        if fs::rename(&self.path, &previous).is_err() && self.path.is_file() {
            let _ = copy_end(&self.path, &previous, self.max);
        }
        if fs::metadata(&previous).is_ok_and(|m| m.len() > self.max) {
            // From before logs had a limit.
            let _ = copy_end(&previous, &previous, self.max);
        }
    }
}

/// Writes the last whole lines of `from`, at most `max` bytes, to `to` (which
/// may be the same file).
fn copy_end(from: &Path, to: &Path, max: u64) -> std::io::Result<()> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = File::open(from)?;
    let skipped = file.metadata()?.len().saturating_sub(max);
    file.seek(SeekFrom::Start(skipped))?;
    let mut end = Vec::new();
    file.take(max).read_to_end(&mut end)?;
    let cut = if skipped == 0 { 0 } else { end.iter().position(|b| *b == b'\n').map_or(0, |n| n + 1) };
    fs::write(to, &end[cut..])
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    const MAX: u64 = 1000;

    /// A log in a folder of its own, removed after.
    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Dir {
            let dir = std::env::temp_dir().join(format!("bd-log-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Dir(dir)
        }
        fn log(&self) -> PathBuf {
            self.0.join("beardictate.log")
        }
        fn read(&self) -> String {
            fs::read_to_string(self.log()).unwrap()
        }
        fn before(&self) -> String {
            fs::read_to_string(self.0.join("beardictate.log.1")).unwrap_or_default()
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn line(n: usize) -> String {
        format!("line {n:04} {}\n", "x".repeat(30))
    }

    fn fill(log: &mut LogFile, lines: std::ops::Range<usize>) {
        for n in lines {
            log.write(line(n).as_bytes());
        }
    }

    #[test]
    fn each_run_keeps_the_one_before() {
        let dir = Dir::new("runs");
        LogFile::open(dir.log(), MAX).write(b"first\n");
        LogFile::open(dir.log(), MAX).write(b"second\n");
        assert_eq!((dir.before().as_str(), dir.read().as_str()), ("first\n", "second\n"));
    }

    #[test]
    fn a_full_log_goes_on_in_a_new_one() {
        let dir = Dir::new("full");
        let mut log = LogFile::open(dir.log(), MAX);
        fill(&mut log, 0..1000);
        assert!(dir.read().len() as u64 <= MAX, "{}", dir.read().len());
        assert!(dir.before().len() as u64 <= MAX);
        // No line lost or cut between the two, and the newest is in the log
        // that "Open the log" opens.
        let both = dir.before() + &dir.read();
        let first: usize = both[5..9].parse().unwrap();
        assert_eq!(both, (first..1000).map(line).collect::<String>());
        assert!(dir.read().ends_with(&line(999)));
        assert!(both.len() as u64 > MAX);
    }

    #[test]
    fn a_log_already_too_big_at_the_start_is_cut_to_its_end() {
        let dir = Dir::new("big");
        fs::write(dir.log(), (0..1000).map(line).collect::<String>()).unwrap();
        LogFile::open(dir.log(), MAX).write(b"new run\n");
        assert_eq!(dir.read(), "new run\n");
        let before = dir.before();
        assert!(before.len() as u64 <= MAX, "{}", before.len());
        assert!(before.starts_with("line ") && before.ends_with(&line(999)), "whole lines, its last ones: {before}");
        assert!(before.len() as u64 > MAX / 2);
    }

    #[test]
    fn a_previous_log_already_too_big_is_cut_too() {
        let dir = Dir::new("big-before");
        fs::write(dir.0.join("beardictate.log.1"), (0..1000).map(line).collect::<String>()).unwrap();
        LogFile::open(dir.log(), MAX).write(b"new run\n");
        assert!(dir.before().len() as u64 <= MAX);
    }

    #[test]
    fn a_log_without_line_ends_is_cut_too() {
        let dir = Dir::new("no-lines");
        fs::write(dir.log(), vec![0xff; 5000]).unwrap();
        LogFile::open(dir.log(), MAX);
        assert!(fs::metadata(dir.0.join("beardictate.log.1")).unwrap().len() <= MAX);
    }

    #[test]
    fn it_stays_capped_when_the_old_log_cant_be_moved() {
        let dir = Dir::new("stuck");
        // Nothing can take a folder's place.
        fs::create_dir_all(dir.0.join("beardictate.log.1").join("in the way")).unwrap();
        let mut log = LogFile::open(dir.log(), MAX);
        fill(&mut log, 0..1000);
        assert!(dir.read().len() as u64 <= MAX);
        assert!(dir.read().ends_with(&line(999)), "it goes on logging");
    }

    #[test]
    fn it_goes_on_when_the_log_itself_cant_be_written_for_a_while() {
        let dir = Dir::new("blocked");
        fs::create_dir_all(dir.log()).unwrap();
        fs::create_dir_all(dir.0.join("beardictate.log.1").join("in the way")).unwrap();
        let mut log = LogFile::open(dir.log(), MAX);
        fill(&mut log, 0..50);
        fs::remove_dir(dir.log()).unwrap();
        fill(&mut log, 50..100);
        assert!(dir.read().ends_with(&line(99)));
        assert!(dir.read().len() as u64 <= MAX);
    }

    /// A program reading the log may let it be written but not moved.
    #[cfg(windows)]
    #[test]
    fn a_log_held_open_by_another_program_is_kept_and_capped() {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        const FILE_SHARE_WRITE: u32 = 2;
        let dir = Dir::new("held");
        let mut log = LogFile::open(dir.log(), MAX);
        fill(&mut log, 0..10);
        let held = fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE).open(dir.log()).unwrap();
        fill(&mut log, 10..1000);
        assert!(dir.read().len() as u64 <= MAX);
        assert!(dir.read().ends_with(&line(999)));
        let before = dir.before();
        assert!(before.starts_with("line ") && before.len() as u64 <= MAX, "{before}");
        drop(held);
        fill(&mut log, 1000..1100);
        assert!(dir.read().ends_with(&line(1099)));
    }

    /// Only reading allowed: nothing can be written until it lets go.
    #[cfg(windows)]
    #[test]
    fn a_log_no_one_may_write_stays_as_it_is_until_it_is_free() {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        let dir = Dir::new("read-only");
        fs::write(dir.log(), "the last run\n").unwrap();
        let held = fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(dir.log()).unwrap();
        let mut log = LogFile::open(dir.log(), MAX);
        fill(&mut log, 0..50);
        drop(held);
        fill(&mut log, 50..100);
        assert!(dir.read().ends_with(&line(99)));
        assert!(dir.read().len() as u64 <= MAX);
    }
}
