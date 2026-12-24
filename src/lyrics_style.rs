//! Preserve source offsets for timed lyrics, including right-to-left text.
use eframe::egui::{self, Color32};
pub(crate) const STYLED_TEXT_LIMIT: usize = 1024;

/// A display section stores the source offset even across bidirectional reordering or wrapping.
pub(crate) fn job(
    text: &str,
    font: egui::FontId,
    ink: Color32,
    max: f32,
    width: impl Fn(&str) -> f32,
) -> (egui::text::LayoutJob, Vec<(usize, bool)>) {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = max;
    let format = egui::TextFormat::simple(font, ink);
    let mut mapping = Vec::new();
    for (c, offset, rtl) in crate::rtl_text::display_wrapped_mapped(text, max, width) {
        job.append(c.encode_utf8(&mut [0; 4]), 0.0, format.clone());
        mapping.push((offset, rtl));
    }
    (job, mapping)
}
