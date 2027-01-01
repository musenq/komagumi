//! 印刷用の色。グレースケールと、黒と白だけの2値にする。

use crate::Rendered;

/// 絵の色の扱い
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tone {
    /// そのまま。色を使っていない絵は、グレースケールになる
    #[default]
    Full,
    /// 色を明るさに変える
    Gray,
    /// 黒と白だけ（モノクロ2階調）。線と文字はくっきり、灰色は網点にする
    Bw,
}

/// 網点の細かさ（1インチあたりの線の数）。600dpiで、1つの点に10pxを使える
const LINES: f32 = 60.0;
/// これより白に近い灰色は白、黒に近い灰色は黒にする。まばらな点が、汚れに見えないようにするため
const CLEAR: f32 = 0.04;
/// 隣り合う所にこれより濃い所と薄い所があれば、線の縁とみなす
const DARK: u8 = 64;
const LIGHT: u8 = 192;

pub(crate) fn apply(image: &mut Rendered, tone: Tone) {
    if tone == Tone::Full {
        return;
    }
    let mut level: Vec<u8> = image
        .rgb
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&[r, g, b]| ((u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114 + 500) / 1000) as u8)
        .collect();
    if tone == Tone::Bw {
        level = halftone(&level, image.width as usize, image.dpi);
    }
    for (to, v) in image.rgb.as_chunks_mut::<3>().0.iter_mut().zip(level) {
        *to = [v; 3];
    }
}

/// 灰色を、45度に並べた網点にする。0が黒、255が白
fn halftone(level: &[u8], width: usize, dpi: f32) -> Vec<u8> {
    let screen = Screen::new(dpi);
    let height = level.len() / width;
    let mut out = vec![255; level.len()];
    for y in 0..height {
        for x in 0..width {
            let v = level[y * width + x];
            let black = match v {
                0 => true,
                255 => false,
                _ if on_line(level, width, height, x, y) => v < 128,
                _ => 1.0 - f32::from(v) / 255.0 > screen.threshold(x, y),
            };
            if black {
                out[y * width + x] = 0;
            }
        }
    }
    out
}

/// 黒い線と白い地の境目か。網点にすると、縁がぎざぎざになる
fn on_line(level: &[u8], width: usize, height: usize, x: usize, y: usize) -> bool {
    let (mut low, mut high) = (255, 0);
    for row in y.saturating_sub(1)..(y + 2).min(height) {
        for v in &level[row * width + x.saturating_sub(1)..row * width + (x + 2).min(width)] {
            (low, high) = (low.min(*v), high.max(*v));
        }
    }
    low < DARK && high > LIGHT
}

/// 網点の濃さの境目。濃くなるほど、点の中心から順に黒くなる
struct Screen {
    /// 1pxで進む角度
    step: f32,
    /// 山の高さから、それより高い所の割合へ
    ranks: Vec<f32>,
}

impl Screen {
    fn new(dpi: f32) -> Self {
        const SIDE: usize = 256;
        const STEPS: usize = 1024;
        let turn = |i: usize| (i as f32 + 0.5) / SIDE as f32 * std::f32::consts::TAU;
        let mut counts = vec![0u32; STEPS];
        for u in 0..SIDE {
            for v in 0..SIDE {
                counts[Self::bin(turn(u), turn(v), STEPS)] += 1;
            }
        }
        // 灰色の濃さと、黒くなる広さがそろうように、高さを割合に直す
        let mut above = (SIDE * SIDE) as f32;
        let whole = above;
        let ranks = counts.into_iter().map(|n| {
            let middle = (above - n as f32 / 2.0) / whole;
            above -= n as f32;
            middle.clamp(CLEAR, 1.0 - CLEAR)
        });
        Self { ranks: ranks.collect(), step: std::f32::consts::TAU * LINES / dpi * std::f32::consts::FRAC_1_SQRT_2 }
    }

    fn bin(u: f32, v: f32, steps: usize) -> usize {
        let height = (u.cos() + v.cos()) / 4.0 + 0.5;
        ((height * steps as f32) as usize).min(steps - 1)
    }

    fn threshold(&self, x: usize, y: usize) -> f32 {
        let (x, y) = (x as f32, y as f32);
        self.ranks[Self::bin((x + y) * self.step, (x - y) * self.step, self.ranks.len())]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dots_are_as_dark_as_the_gray() {
        for gray in [26u8, 77, 128, 179, 230] {
            let out = halftone(&vec![gray; 600 * 600], 600, 600.0);
            assert!(out.iter().all(|v| [0, 255].contains(v)));
            let dark = out.iter().filter(|v| **v == 0).count() as f32 / out.len() as f32;
            assert!((dark - (1.0 - f32::from(gray) / 255.0)).abs() < 0.02, "{gray}: {dark}");
        }
        // ほとんど白い所と黒い所には、点を残さない
        assert!(halftone(&vec![250; 10_000], 100, 600.0).iter().all(|v| *v == 255));
        assert!(halftone(&vec![5; 10_000], 100, 600.0).iter().all(|v| *v == 0));
    }

    #[test]
    fn edges_of_lines_stay_sharp() {
        // 白い地の、ぼけた縁のある縦線
        let row = [255, 255, 200, 0, 0, 0, 90, 255, 255, 255];
        let out = halftone(&row.repeat(10), 10, 600.0);
        assert!(out.chunks(10).all(|r| r == [255, 255, 255, 0, 0, 0, 0, 255, 255, 255]));
    }
}
