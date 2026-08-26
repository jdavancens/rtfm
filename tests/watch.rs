//! The watch must follow the file on screen, not only the launch file.
//!
//! These tests touch the filesystem and wait on real events, so the timeout is
//! generous. A long timeout costs time only when the test fails.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

/// Long enough for FSEvents on macOS, which is the slowest backend here.
const TIMEOUT: Duration = Duration::from_secs(10);

/// Write the way an editor saves: to a temporary file, then rename over the
/// target. This is the case that breaks a watch on the file's inode.
fn atomic_write(path: &Path, text: &str) {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text).expect("write temp file");
    std::fs::rename(&tmp, path).expect("rename over target");
}

/// A scratch directory that removes itself.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("rtfm-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create scratch dir");
        Self(dir)
    }

    fn file(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, text).expect("write fixture");
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_save_reaches_the_channel() {
    let scratch = Scratch::new("save");
    let a = scratch.file("a.md", "# a\n");

    let (tx, rx) = mpsc::channel();
    let _watcher = rtfm::watch::watch(&a, tx).expect("start the watch");

    atomic_write(&a, "# a changed\n");
    rx.recv_timeout(TIMEOUT).expect("no event for a.md");
}

#[test]
fn the_watch_moves_to_a_second_file() {
    let scratch = Scratch::new("retarget");
    let a = scratch.file("a.md", "# a\n");
    let b = scratch.file("b.md", "# b\n");

    let (tx, rx) = mpsc::channel();
    let watcher = rtfm::watch::watch(&a, tx.clone()).expect("start the watch");

    atomic_write(&a, "# a changed\n");
    rx.recv_timeout(TIMEOUT).expect("no event for a.md");

    // Following a link drops the old watch and starts a new one.
    drop(watcher);
    let _watcher = rtfm::watch::watch(&b, tx).expect("start the second watch");

    atomic_write(&b, "# b changed\n");
    rx.recv_timeout(TIMEOUT)
        .expect("no event for b.md after retarget");
}
