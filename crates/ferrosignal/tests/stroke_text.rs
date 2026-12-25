// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for `ferrosignal::render::stroke_text`.

use ferrosignal::render::stroke_text::*;

#[test]
fn renders_ascii_glyph_segments_without_panicking() {
    let segs = layout_text_segments("1kHz -3dB", 10.0, 20.0, 12.0);
    assert!(!segs.is_empty());
    assert!(measure_text_width("1kHz", 10.0) > 20.0);

    let fallback = glyph_strokes('\u{FFFD}');
    for ch in ['—', '–', '•', '·', '°', '±', 'µ', 'μ', 'Ω', '∠', 'Δ'] {
        assert_ne!(
            glyph_strokes(ch),
            fallback,
            "expected bespoke glyph for {ch:?}"
        );
    }
}
