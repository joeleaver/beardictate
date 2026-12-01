//! The log file. Each run starts a new one and keeps the one before as
//! `beardictate.log.1`; so does a log that reaches [`MAX`], mid-run. A run
//! can last for weeks, and what goes wrong in it (a microphone that won't
//! come back) can log all that time. Each holds at most that, whatever an
//! earlier version left, but for what follows.
//!
//! Another program may hold a log open. Linux doesn't mind; Windows then
//! refuses to move it, so it's copied and emptied instead. If it can't even
//! be written, nothing is until it can.
//!
//! A log that can't be kept as the previous one (that one is held open, the
//! disk is full) isn't emptied: it goes on past [`MAX`], trying again every
//! so often. It can't grow for ever, though. At twice [`MAX`] its older half
//! is dropped: the newest lines are the ones that say what is going wrong,
//! and stopping instead would freeze the log for good where the obstacle is
//! for good. A previous log that is too long and can't be cut stays whole
//! until a later try can.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// How large the log gets: about 50,000 lines.
pub const MAX: u64 = 5 * 1024 * 1024;

pub struct LogFile {
    path: PathBuf,
    max: u64,
    /// `None` while it can't be written.
    file: Option<File>,
    /// How much is in it. Without a file it goes on counting, so it's tried
    /// again after a while.
    size: u64,
    /// The size at which a new one is started.
    full: u64,
}

impl LogFile {
    /// Starts a new log at `path`, of at most `max` bytes.
    pub fn open(path: PathBuf, max: u64) -> Self {
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let mut log = Self { path, max, file: None, size: 0, full: max };
        log.start_new(0);
        log
    }

    /// Writes one line (or several), whole.
    pub fn write(&mut self, lines: &[u8]) {
        let len = lines.len() as u64;
        if self.size > 0 && self.size + len > self.full {
            self.start_new(len);
        }
        if let Some(file) = self.file.as_mut()
            && file.write_all(lines).is_err()
        {
            // The disk is full. What isn't in it doesn't count: a log with
            // next to nothing in it would take the previous one's place.
            let _ = file.set_len(self.size).and_then(|()| file.seek(SeekFrom::Start(self.size)));
            return;
        }
        self.size += len;
    }

    /// Keeps the log as the previous one, and starts anew; or goes on with
    /// it, if it can't be kept. `len` is about to be written.
    fn start_new(&mut self, len: u64) {
        // Windows moves no file we hold open ourselves.
        self.file = None;
        let previous = self.path.with_extension("log.1");
        // How much is written before it's tried again, if this fails.
        let room = len.max(self.max / 16);
        let opened = if fs::rename(&self.path, &previous).is_ok() || matches!(self.path.try_exists(), Ok(false)) {
            OpenOptions::new().write(true).create_new(true).open(&self.path).map(|file| (file, 0))
        } else {
            self.empty_or_go_on(&previous, room)
        };
        if fs::metadata(&previous).is_ok_and(|m| m.is_file() && m.len() > self.max) {
            // From before logs had a limit, or it went on past it.
            let last = File::open(&previous).and_then(|mut file| last_lines(&mut file, self.max));
            let _ = last.and_then(|last| replace(&previous, &last));
        }
        (self.file, self.size, self.full) = match opened {
            Ok((file, size)) => (Some(file), size, self.max.max(size + room)),
            Err(_) => (None, self.max - self.max / 16, self.max),
        };
    }

    /// The log can't be moved: copies it and empties it. If it can't be
    /// copied it's all still there, to go on with, less its older half when
    /// `room` wouldn't fit. The file to write to, and how much is in it.
    fn empty_or_go_on(&self, previous: &Path, room: u64) -> io::Result<(File, u64)> {
        // Opened first: a copy of what can't be emptied would only cost the
        // previous log.
        let mut log = OpenOptions::new().read(true).write(true).open(&self.path)?;
        let copied = last_lines(&mut log, self.max).and_then(|last| replace(previous, &last));
        if copied.is_ok() {
            log.set_len(0)?;
        }
        let size = log.metadata()?.len();
        if size + room > 2 * self.max {
            // No more than half, so it's written over what is dropped: a
            // write that fails costs none of the half that is kept.
            let last = last_lines(&mut log, self.max.min(size / 2))?;
            log.rewind()?;
            log.write_all(&last)?;
            log.set_len(last.len() as u64)?;
        }
        let size = log.seek(SeekFrom::End(0))?;
        Ok((log, size))
    }
}

/// The last whole lines of `file`, at most `max` bytes.
fn last_lines(file: &mut File, max: u64) -> io::Result<Vec<u8>> {
    let skipped = file.metadata()?.len().saturating_sub(max);
    file.seek(SeekFrom::Start(skipped))?;
    let mut end = Vec::new();
    file.take(max).read_to_end(&mut end)?;
    let cut = if skipped == 0 { 0 } else { end.iter().position(|b| *b == b'\n').map_or(0, |n| n + 1) };
    end.drain(..cut);
    Ok(end)
}

/// Writes `bytes` to the file at `path`, in place of what it has only once
/// they're all written.
fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let new = path.with_extension("new");
    let replaced = fs::write(&new, bytes).and_then(|()| fs::rename(&new, path));
    if replaced.is_err() {
        // It may be part written, with the disk full.
        let _ = fs::remove_file(&new);
    }
    replaced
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
        fn previous(&self) -> PathBuf {
            self.0.join("beardictate.log.1")
        }
        /// Where the previous log is written before it's put in its place.
        fn new_previous(&self) -> PathBuf {
            self.0.join("beardictate.log.new")
        }
        fn before(&self) -> String {
            fs::read_to_string(self.previous()).unwrap_or_default()
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Nothing can be kept: a folder is where the previous log goes.
    fn blocked(name: &str) -> Dir {
        let dir = Dir::new(name);
        fs::create_dir_all(dir.previous().join("in the way")).unwrap();
        dir
    }

    /// `text` is the lines up to `last`, none lost or cut; the first of them.
    fn first_of(text: &str, last: usize) -> usize {
        let first: usize = text[5..9].parse().unwrap();
        assert_eq!(text, (first..=last).map(line).collect::<String>());
        first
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
        // Nowhere to keep it, so all it holds is its own.
        assert!(dir.read().len() as u64 <= 2 * MAX, "{}", dir.read().len());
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
        assert!(dir.read().len() as u64 <= 2 * MAX);
    }

    #[test]
    fn the_last_runs_log_is_not_lost_when_it_cant_be_kept() {
        let dir = blocked("last-run");
        fs::write(dir.log(), "the last run\n").unwrap();
        LogFile::open(dir.log(), MAX).write(b"this run\n");
        assert_eq!(dir.read(), "the last run\nthis run\n");
    }

    #[test]
    fn a_full_log_that_cant_be_kept_loses_only_its_oldest_lines() {
        let dir = blocked("only-oldest");
        let mut log = LogFile::open(dir.log(), MAX);
        for n in 0..1000 {
            log.write(line(n).as_bytes());
            let now = dir.read();
            let first = first_of(&now, n);
            assert!(now.len() as u64 <= 2 * MAX, "{}", now.len());
            assert!(first == 0 || now.len() as u64 > MAX / 2, "{first}");
        }
    }

    #[test]
    fn it_is_kept_once_it_can_be() {
        let dir = blocked("kept-later");
        let mut log = LogFile::open(dir.log(), MAX);
        fill(&mut log, 0..30);
        fs::remove_dir_all(dir.previous()).unwrap();
        fill(&mut log, 30..33);
        assert!(dir.before().len() as u64 <= MAX && dir.read().len() as u64 <= MAX);
        assert!(first_of(&(dir.before() + &dir.read()), 32) < 15);
    }

    #[test]
    fn it_is_not_tried_again_on_every_line() {
        let dir = blocked("every-line");
        let big = 100 * MAX;
        let mut log = LogFile::open(dir.log(), big);
        let mut tries = 0;
        for n in 0..4 * big as usize / line(0).len() {
            let full = log.full;
            log.write(line(n % 1000).as_bytes());
            tries += usize::from(log.full != full);
        }
        assert!((4..=80).contains(&tries), "{tries}");
    }

    #[test]
    fn a_huge_log_that_cant_be_kept_is_cut_where_it_is() {
        let dir = blocked("huge");
        fs::write(dir.log(), (0..1000).map(line).collect::<String>()).unwrap();
        let _log = LogFile::open(dir.log(), MAX);
        assert!(dir.read().len() as u64 <= MAX);
        assert!(first_of(&dir.read(), 999) > 900);
    }

    /// As with no room for it.
    #[test]
    fn a_previous_log_that_cant_be_cut_stays_whole() {
        let dir = Dir::new("uncut");
        let old: String = (0..1000).map(line).collect();
        fs::write(dir.previous(), &old).unwrap();
        fs::create_dir_all(dir.new_previous()).unwrap();
        LogFile::open(dir.log(), MAX).write(b"new run\n");
        assert_eq!(dir.before(), old);
        assert_eq!(dir.read(), "new run\n");
    }

    #[test]
    fn a_failed_replacement_costs_nothing_and_leaves_nothing() {
        let dir = Dir::new("replace");
        fs::write(dir.previous(), "before\n").unwrap();
        replace(&dir.previous(), b"after\n").unwrap();
        assert_eq!(dir.before(), "after\n");
        let in_the_way = dir.log();
        fs::create_dir_all(in_the_way.join("a file")).unwrap();
        assert!(replace(&in_the_way, b"lost").is_err());
        assert!(!in_the_way.with_extension("new").exists());
    }

    /// The same with a write that really fails partway, as on a full disk:
    /// this test once more in a process that can write no file past 500
    /// bytes.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_write_that_fails_partway_costs_neither_log() {
        const IN: &str = "BD_LOG_TEST_FILES_LIMITED";
        if let Ok(log) = std::env::var(IN) {
            fill(&mut LogFile::open(log.into(), MAX), 0..100);
            return;
        }
        let dir = Dir::new("partway");
        let old: String = (0..1000).map(line).collect();
        fs::write(dir.previous(), &old).unwrap();
        let ran = std::process::Command::new("sh")
            // Past the limit, a write then fails rather than ending it.
            .args(["-c", "trap '' XFSZ; exec timeout 60 prlimit --fsize=500 \"$0\" --exact \"$1\""])
            .arg(std::env::current_exe().unwrap())
            .arg("log_file::tests::a_write_that_fails_partway_costs_neither_log")
            .env(IN, dir.log())
            .output()
            .unwrap();
        assert!(ran.status.success(), "{ran:?}");
        assert_eq!(first_of(&dir.read(), 11), 0, "what fits, in whole lines");
        assert_eq!(dir.before(), old);
        assert!(!dir.new_previous().exists());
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

    /// Windows can neither move a log onto the previous one nor write that
    /// one while a program holds it open for itself.
    #[cfg(windows)]
    #[test]
    fn a_previous_log_held_open_costs_neither() {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        let dir = Dir::new("previous-held");
        fs::write(dir.previous(), "before that\n").unwrap();
        fs::write(dir.log(), (0..20).map(line).collect::<String>()).unwrap();
        let held = fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(dir.previous()).unwrap();
        let mut log = LogFile::open(dir.log(), MAX);
        fill(&mut log, 20..40);
        assert_eq!(first_of(&dir.read(), 39), 0);
        assert_eq!(dir.before(), "before that\n");
        fill(&mut log, 40..1000);
        assert!(dir.read().len() as u64 <= 2 * MAX);
        first_of(&dir.read(), 999);
        assert!(!dir.new_previous().exists());
        drop(held);
        fill(&mut log, 1000..1010);
        assert!(dir.before().len() as u64 <= MAX && dir.read().len() as u64 <= MAX);
        first_of(&(dir.before() + &dir.read()), 1009);
    }

    /// The same of the log itself: the copy that stands in for moving it
    /// can't take the held previous log's place.
    #[cfg(windows)]
    #[test]
    fn both_logs_held_open_cost_neither() {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        const FILE_SHARE_WRITE: u32 = 2;
        let dir = Dir::new("both-held");
        fs::write(dir.previous(), "before that\n").unwrap();
        fs::write(dir.log(), (0..20).map(line).collect::<String>()).unwrap();
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
        let _held = [dir.previous(), dir.log()].map(|p| fs::OpenOptions::new().read(true).share_mode(share).open(p).unwrap());
        let mut log = LogFile::open(dir.log(), MAX);
        fill(&mut log, 20..40);
        assert_eq!(first_of(&dir.read(), 39), 0);
        assert_eq!(dir.before(), "before that\n");
    }
}
