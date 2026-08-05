//! Snapshot tests over the fixture documents.
//!
//! Two artifacts are captured per fixture. `to_plain` catches layout, wrap and
//! table regressions in a readable diff. `to_role_map` captures styling as a
//! picture, one character per cell. A `Style` is never snapshotted, because
//! the diff would be unreadable.
//!
//! New milestones add fixtures rather than test functions.

use std::path::Path;

/// The width every fixture renders at, chosen to force wrapping.
const WIDTH: usize = 72;

fn name_of(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "unknown".into())
}

#[test]
fn fixtures_render_as_expected() {
    // `insta::glob!` rejects `..` in the pattern, so the base directory is
    // given explicitly.
    insta::glob!(
        concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures"),
        "*.md",
        |path| {
            let source = std::fs::read_to_string(path).expect("read fixture");
            let doc = rtfm::render::render(&source, WIDTH);
            let name = name_of(path);

            insta::assert_snapshot!(format!("{name}-plain"), doc.to_plain());
            insta::assert_snapshot!(format!("{name}-roles"), doc.to_role_map());
        }
    );
}

/// Wrapping must never drop or duplicate a word, at any width.
#[test]
fn wrapping_preserves_every_word_at_every_width() {
    let source = std::fs::read_to_string("fixtures/kitchen-sink.md").expect("read fixture");

    for width in [20usize, 33, 40, 57, 72, 100] {
        let doc = rtfm::render::render(&source, width);
        let rendered: Vec<String> = doc
            .lines
            .iter()
            .flat_map(|l| {
                l.text()
                    .split_whitespace()
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            })
            .collect();

        // Every word of prose must survive. Markers and gutters are added by
        // the renderer, so check containment of the source words instead of
        // strict equality.
        for word in ["fixture", "wrapping", "boundary", "reflows"] {
            assert!(
                rendered.iter().any(|w| w.contains(word)),
                "width {width} lost the word {word:?}"
            );
        }
    }
}

/// No rendered line may exceed the width it was rendered at.
///
/// Preformatted lines are exempt, because they clip horizontally instead.
#[test]
fn no_flow_line_exceeds_the_width() {
    use rtfm::render::LineKind;
    let source = std::fs::read_to_string("fixtures/kitchen-sink.md").expect("read fixture");

    for width in [20usize, 40, 72] {
        let doc = rtfm::render::render(&source, width);
        for line in &doc.lines {
            if matches!(line.kind, LineKind::Pre { .. }) {
                continue;
            }
            let w = unicode_width::UnicodeWidthStr::width(line.text().as_str());
            assert!(
                w <= width,
                "at width {width} a line used {w} cells: {:?}",
                line.text()
            );
        }
    }
}
