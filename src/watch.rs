//! Watch a file and report when it changes.
//!
//! Two things make this harder than it looks.
//!
//! Editors save by atomic rename. A watcher registered on the file itself
//! stops firing after the first save, because the inode it watched is gone.
//! The parent directory is watched instead, and events are filtered by path.
//!
//! One save produces a burst of events. `Debounce` coalesces the burst into a
//! single reload. It takes the time as an argument, so it is testable without
//! sleeping.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long to wait after the last event before reloading.
pub const WINDOW: Duration = Duration::from_millis(100);

/// A live watch. Dropping it stops the watch.
pub type Handle = notify::RecommendedWatcher;

/// Coalesces a burst of file events into one reload.
#[derive(Debug)]
pub struct Debounce {
    window: Duration,
    pending: Option<Instant>,
}

impl Debounce {
    pub fn new(window: Duration) -> Self {
        Self {
            window,
            pending: None,
        }
    }

    /// Record that the file changed.
    ///
    /// A later event pushes the deadline back, so a stream of saves settles
    /// before anything is re-read.
    pub fn note(&mut self, now: Instant) {
        self.pending = Some(now);
    }

    /// Whether a reload is due, consuming it if so.
    pub fn take_due(&mut self, now: Instant) -> bool {
        match self.pending {
            Some(last) if now.duration_since(last) >= self.window => {
                self.pending = None;
                true
            }
            _ => false,
        }
    }

    /// How long to wait before the pending reload comes due.
    ///
    /// The event loop uses this as its timeout, so it sleeps instead of
    /// spinning.
    pub fn wait_for(&self, now: Instant) -> Option<Duration> {
        let last = self.pending?;
        Some(self.window.saturating_sub(now.duration_since(last)))
    }
}

/// Whether a filesystem event concerns the file being viewed.
///
/// Comparison is by the resolved path, so a rename of a sibling file in the
/// same directory is ignored.
pub fn concerns(event_paths: &[PathBuf], target: &Path) -> bool {
    // An atomic rename reports several paths, including a temporary file, so
    // any match in the batch counts.
    event_paths.iter().any(|p| p == target)
}

/// Read the file, tolerating the gap during an atomic rename.
///
/// While an editor renames its temporary file over the target, the path
/// briefly does not exist. One retry covers that window.
pub fn read_with_retry(path: &Path) -> std::io::Result<String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            std::thread::sleep(Duration::from_millis(20));
            std::fs::read_to_string(path)
        }
        Err(e) => Err(e),
    }
}

/// Start watching `path`, sending `()` on every relevant change.
///
/// The returned watcher must be kept alive. Dropping it stops the watch.
///
/// The parent directory is watched rather than the file, because editors save
/// by atomic rename and a watch on the file's inode would stop firing.
pub fn watch(path: &Path, tx: std::sync::mpsc::Sender<()>) -> notify::Result<Handle> {
    use notify::{EventKind, RecursiveMode, Watcher};

    // Resolve the path so a symlinked document is compared consistently. If it
    // cannot be resolved, fall back to the path as given.
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let dir = target
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));

    let watched = target.clone();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        let Ok(event) = res else { return };
        if !matches!(
            event.kind,
            EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
        ) {
            return;
        }
        // Resolve each reported path the same way before comparing.
        let paths: Vec<PathBuf> = event
            .paths
            .iter()
            .map(|p| std::fs::canonicalize(p).unwrap_or_else(|_| p.clone()))
            .collect();
        if concerns(&paths, &watched) {
            let _ = tx.send(());
        }
    })?;

    watcher.watch(&dir, RecursiveMode::NonRecursive)?;
    Ok(watcher)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t0() -> Instant {
        Instant::now()
    }

    #[test]
    fn nothing_is_due_before_an_event() {
        let mut d = Debounce::new(WINDOW);
        assert!(!d.take_due(t0()));
    }

    #[test]
    fn a_reload_is_not_due_until_the_window_passes() {
        let start = t0();
        let mut d = Debounce::new(WINDOW);
        d.note(start);
        assert!(!d.take_due(start + Duration::from_millis(50)));
    }

    #[test]
    fn a_reload_comes_due_after_the_window() {
        let start = t0();
        let mut d = Debounce::new(WINDOW);
        d.note(start);
        assert!(d.take_due(start + Duration::from_millis(150)));
    }

    #[test]
    fn a_burst_produces_exactly_one_reload() {
        let start = t0();
        let mut d = Debounce::new(WINDOW);
        for ms in [0, 10, 20, 30] {
            d.note(start + Duration::from_millis(ms));
        }
        assert!(d.take_due(start + Duration::from_millis(200)));
        // The burst is spent. A second call must not fire again.
        assert!(!d.take_due(start + Duration::from_millis(300)));
    }

    #[test]
    fn a_later_event_extends_the_window() {
        let start = t0();
        let mut d = Debounce::new(WINDOW);
        d.note(start);
        d.note(start + Duration::from_millis(90));
        // 120ms after the first event, but only 30ms after the last.
        assert!(!d.take_due(start + Duration::from_millis(120)));
        assert!(d.take_due(start + Duration::from_millis(200)));
    }

    #[test]
    fn wait_for_reports_the_remaining_time() {
        let start = t0();
        let mut d = Debounce::new(WINDOW);
        assert_eq!(d.wait_for(start), None);
        d.note(start);
        let left = d.wait_for(start + Duration::from_millis(40)).unwrap();
        assert!(
            left <= Duration::from_millis(60) && left > Duration::from_millis(50),
            "unexpected wait: {left:?}"
        );
    }

    #[test]
    fn an_event_for_our_file_is_ours() {
        let target = PathBuf::from("/docs/readme.md");
        assert!(concerns(&[PathBuf::from("/docs/readme.md")], &target));
    }

    #[test]
    fn an_event_for_a_sibling_file_is_ignored() {
        let target = PathBuf::from("/docs/readme.md");
        assert!(!concerns(&[PathBuf::from("/docs/other.md")], &target));
    }

    #[test]
    fn one_matching_path_in_a_batch_is_enough() {
        // An atomic rename reports both the temporary file and the target.
        let target = PathBuf::from("/docs/readme.md");
        let paths = vec![
            PathBuf::from("/docs/.readme.md.swp"),
            PathBuf::from("/docs/readme.md"),
        ];
        assert!(concerns(&paths, &target));
    }
}
