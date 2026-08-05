//! Render mermaid diagrams as text art.
//!
//! The layout work is done by the `mermaid-text` crate. This module owns the
//! failure policy: a diagram that cannot be drawn must never take the document
//! down with it. Both an error and a panic fall back to showing the source as
//! a code block.

use std::panic::{self, AssertUnwindSafe};

/// Run `f`, turning a panic into `None`.
///
/// A panic inside the diagram renderer would otherwise unwind through the draw
/// loop and kill the viewer. The panic message is suppressed as well, because
/// rtfm draws on the alternate screen and a stray line on stderr would corrupt
/// it.
///
/// The hook is global, so this must run on one thread. rtfm renders on the
/// main thread only.
fn guard<T>(f: impl FnOnce() -> Option<T>) -> Option<T> {
    let previous = panic::take_hook();
    panic::set_hook(Box::new(|_| {}));
    let result = panic::catch_unwind(AssertUnwindSafe(f));
    panic::set_hook(previous);
    result.ok().flatten()
}

/// Render mermaid source to lines of text art.
///
/// Returns `None` when the diagram cannot be drawn, so the caller can fall
/// back to a plain code block.
pub fn render(source: &str, width: usize) -> Option<Vec<String>> {
    if source.trim().is_empty() {
        return None;
    }
    let art = guard(|| mermaid_text::render_with_width(source, Some(width)).ok())?;
    let art = art.trim_end_matches('\n');
    if art.is_empty() {
        return None;
    }
    Some(art.split('\n').map(str::to_string).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The panic hook is global, and the test runner is multi-threaded. Every
    /// test that reaches `guard` takes this lock, so the hook swap inside it
    /// cannot race with another test.
    static HOOK_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn hook_guard() -> std::sync::MutexGuard<'static, ()> {
        HOOK_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn a_flowchart_is_drawn_with_box_characters() {
        let _lock = hook_guard();
        let art = render("graph LR; A[Build] --> B[Test]", 60).expect("flowchart should render");
        let joined = art.join("\n");
        assert!(joined.contains("Build"), "got:\n{joined}");
        assert!(joined.contains("Test"), "got:\n{joined}");
        assert!(joined.contains('┌'), "expected box drawing, got:\n{joined}");
    }

    #[test]
    fn a_sequence_diagram_is_drawn() {
        let _lock = hook_guard();
        // The crate supports far more than flowcharts, so this must not fall
        // back.
        let src = "sequenceDiagram\n    Alice->>Bob: Hello Bob";
        let art = render(src, 60).expect("sequence diagram should render");
        assert!(art.join("\n").contains("Alice"));
    }

    #[test]
    fn text_that_is_not_a_diagram_falls_back() {
        let _lock = hook_guard();
        assert!(render("hello world this is not mermaid", 60).is_none());
    }

    #[test]
    fn empty_input_falls_back() {
        let _lock = hook_guard();
        assert!(render("", 60).is_none());
        assert!(render("   \n  ", 60).is_none());
    }

    /// The width is a hint, not a limit.
    ///
    /// `mermaid-text` compresses spacing when asked for a narrow width, but it
    /// will still emit a line wider than the request rather than break a
    /// diagram. This is exactly why diagram art is preformatted and clips
    /// horizontally instead of wrapping.
    #[test]
    fn art_can_exceed_the_requested_width() {
        let _lock = hook_guard();
        let src = "graph LR; A[Build] --> B[Test] --> C[Deploy] --> D[Ship] --> E[Done]";
        let art = render(src, 20).expect("should render");
        let widest = art
            .iter()
            .map(|l| unicode_width::UnicodeWidthStr::width(l.as_str()))
            .max()
            .unwrap_or(0);
        assert!(
            widest > 20,
            "the width is documented as a hint; if it became a hard limit, \
             revisit whether diagram lines still need to clip (widest {widest})"
        );
    }

    #[test]
    fn a_narrow_request_is_no_wider_than_a_generous_one() {
        let _lock = hook_guard();
        let src = "graph LR; A[Build] --> B[Test] --> C[Deploy] --> D[Ship] --> E[Done]";
        let widest = |w| {
            render(src, w)
                .expect("should render")
                .iter()
                .map(|l| unicode_width::UnicodeWidthStr::width(l.as_str()))
                .max()
                .unwrap_or(0)
        };
        assert!(widest(20) <= widest(200), "the hint had no effect at all");
    }

    #[test]
    fn a_panic_is_caught_and_becomes_a_fallback() {
        let _lock = hook_guard();
        let caught = guard(|| -> Option<u8> { panic!("boom") });
        assert!(caught.is_none());
    }

    #[test]
    fn the_panic_hook_is_restored_afterwards() {
        let _lock = hook_guard();
        // A suppressed hook must not leak into the rest of the program.
        let marker = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let seen = marker.clone();
        panic::set_hook(Box::new(move |_| {
            seen.store(true, std::sync::atomic::Ordering::SeqCst);
        }));

        let _ = guard(|| -> Option<u8> { panic!("inner") });

        // The outer hook must still be installed and must still fire.
        let _ = panic::catch_unwind(|| panic!("outer"));
        assert!(
            marker.load(std::sync::atomic::Ordering::SeqCst),
            "the original panic hook was not restored"
        );
        let _ = panic::take_hook();
    }

    #[test]
    fn a_value_passes_through_the_guard() {
        let _lock = hook_guard();
        assert_eq!(guard(|| Some(7u8)), Some(7));
    }
}
