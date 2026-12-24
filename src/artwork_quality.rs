//! Verify the artwork itself before replacing an existing thumbnail.
use eframe::egui::ColorImage;

pub(super) fn edge(image: &ColorImage) -> usize {
    image.size[0].min(image.size[1])
}

// Compare spatial color rather than a palette. Sample fixed-size patches so
// the cost is bounded even for a large input. A flat placeholder is ambiguous.
const GRID: usize = 12;
pub(super) type Fingerprint = [[i32; 3]; GRID * GRID];

pub(super) fn fingerprint(image: &ColorImage) -> Option<Fingerprint> {
    let [w, h] = image.size;
    if edge(image) < 32 || w.abs_diff(h) > edge(image) / 12 { return None; }
    let mut cells = [[0; 3]; GRID * GRID];
    let mut total = [0; 3];
    for (i, cell) in cells.iter_mut().enumerate() {
        for y in 0..6 {
            let row = ((i / GRID * 6 + y) * 2 + 1) * h / (GRID * 12);
            for x in 0..6 {
                let col = ((i % GRID * 6 + x) * 2 + 1) * w / (GRID * 12);
                let pixel = image.pixels[row * w + col];
                if pixel.a() < 245 { return None; }
                for (channel, value) in cell.iter_mut().zip(pixel.to_array()) {
                    *channel += i32::from(value);
                }
            }
        }
        for c in 0..3 {
            cell[c] /= 36;
            total[c] += cell[c];
        }
    }
    let count = cells.len() as i32;
    let variance: i32 = cells.iter().map(|cell| {
        (0..3).map(|c| (cell[c] - total[c] / count).pow(2)).sum::<i32>()
    }).sum();
    (variance > count * 3 * 12 * 12).then_some(cells)
}

pub(super) fn same_cover(a: &ColorImage, b: &ColorImage) -> bool {
    let (Some(a), Some(b)) = (fingerprint(a), fingerprint(b)) else { return false; };
    same_layout(&a,&b)
}

pub(super) fn same_layout(a:&Fingerprint,b:&Fingerprint)->bool{
    let mut error = 0;
    for (x, y) in a.iter().flatten().zip(b.iter().flatten()) {
        let delta = (x - y).abs();
        if delta > 48 { return false; }
        error += delta * delta;
    }
    error <= a.len() as i32 * 3 * 12 * 12
}

#[cfg(windows)]
pub(super) fn upgradeable(image: &ColorImage) -> bool {
    edge(image) < 384 && fingerprint(image).is_some()
}

#[cfg(test)]
pub(super) fn fixture(n: usize, reversed: bool) -> ColorImage {
    use eframe::egui::Color32;
    let mut image = ColorImage::new([n,n], Color32::BLACK);
    for (i, pixel) in image.pixels.iter_mut().enumerate() {
        if (i % n < n / 2) ^ reversed { *pixel = Color32::WHITE; }
    }
    image
}

#[test]
fn artwork_identity_requires_the_same_spatial_pattern() {
    let large = fixture(768, false);
    assert!(same_cover(&fixture(96, false), &large));
    assert!(!same_cover(&fixture(96, true), &large));
    let flat = ColorImage::new([64,64], eframe::egui::Color32::GRAY);
    assert!(!same_cover(&flat, &flat));
}
