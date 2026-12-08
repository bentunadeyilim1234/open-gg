//! The OpenGG mark (an open ring with a dot, orange gradient) drawn at any size, so the tray and
//! window icons stay sharp at every DPI. Same geometry as `assets/logo.svg` (256 x 256 units).

/// Gradient stops from bottom-left to top-right.
const STOPS: [(f32, [f32; 3]); 3] = [(0.0, [238.0, 67.0, 39.0]), (0.5, [255.0, 138.0, 30.0]), (1.0, [255.0, 198.0, 61.0])];
const MID_R: f32 = 87.0; // ring centre line (inner 68, outer 106)
const HALF_W: f32 = 19.0;
const DOT_R: f32 = 28.0;
/// The ring runs clockwise from -38 deg to 268 deg; the gap is at the top right.
const ARC: (f32, f32) = (-38.0, 268.0);

/// Signed distance (in logo units) to the mark: negative inside.
fn distance(x: f32, y: f32) -> f32 {
    let (dx, dy) = (x - 128.0, y - 128.0);
    let d = (dx * dx + dy * dy).sqrt();
    let deg = dy.atan2(dx).to_degrees();
    let in_arc = (deg - ARC.0).rem_euclid(360.0) <= ARC.1 - ARC.0;
    let ring = if in_arc { (d - MID_R).abs() - HALF_W } else {
        [ARC.0, ARC.1].iter().map(|a| {
            let (cx, cy) = (128.0 + MID_R * a.to_radians().cos(), 128.0 + MID_R * a.to_radians().sin());
            ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - HALF_W
        }).fold(f32::MAX, f32::min)
    };
    ring.min(d - DOT_R)
}

fn colour(x: f32, y: f32) -> [f32; 3] {
    let t = (((x - 28.0) + (228.0 - y)) / 400.0).clamp(0.0, 1.0);
    let i = if t < STOPS[1].0 { 0 } else { 1 };
    let (t0, c0) = STOPS[i];
    let (t1, c1) = STOPS[i + 1];
    let k = (t - t0) / (t1 - t0);
    [0, 1, 2].map(|j| c0[j] + (c1[j] - c0[j]) * k)
}

/// RGBA pixels of a `size` x `size` icon on a transparent background, anti-aliased.
pub fn rgba(size: usize) -> Vec<u8> {
    let scale = 256.0 / size as f32;
    let mut v = vec![0u8; size * size * 4];
    for py in 0..size { for px in 0..size {
        let (x, y) = ((px as f32 + 0.5) * scale, (py as f32 + 0.5) * scale);
        let a = (0.5 - distance(x, y) / scale).clamp(0.0, 1.0);
        if a == 0.0 { continue; }
        let c = colour(x, y);
        v[(py * size + px) * 4..][..4].copy_from_slice(&[c[0] as u8, c[1] as u8, c[2] as u8, (a * 255.0) as u8]);
    }}
    v
}

#[cfg(test)]
mod tests {
    #[test]
    fn draws_ring_dot_and_gap() {
        let px = |v: &[u8], s: usize, x: usize, y: usize| v[(y * s + x) * 4 + 3];
        let v = super::rgba(256);
        assert_eq!(px(&v, 256, 128, 128), 255, "dot");
        assert_eq!(px(&v, 256, 128, 128 + 87), 255, "ring bottom");
        assert_eq!(px(&v, 256, 128, 128 - 50), 0, "between dot and ring");
        // Middle of the gap, at -65 deg on the ring line.
        let (gx, gy) = (128.0 + 87.0 * (-65f32).to_radians().cos(), 128.0 + 87.0 * (-65f32).to_radians().sin());
        assert_eq!(px(&v, 256, gx as usize, gy as usize), 0, "gap");
    }
}
