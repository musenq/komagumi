//! 画像をコマに合わせる計算。画像の中身は読まず、寸法だけを使う。

use std::path::Path;

use image::ImageDecoder;
use image::metadata::Orientation;

use crate::layout::{Point, Polygon};

/// 画像の寸法（px）。撮影の向きの情報があれば、回したあとの寸法を返す
pub fn image_size(path: &Path) -> Result<Point, String> {
    let reader =
        image::ImageReader::open(path).and_then(image::ImageReader::with_guessed_format).map_err(|e| e.to_string())?;
    let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let (w, h) = decoder.dimensions();
    let turned = matches!(
        decoder.orientation().map_err(|e| e.to_string())?,
        Orientation::Rotate90 | Orientation::Rotate270 | Orientation::Rotate90FlipH | Orientation::Rotate270FlipH
    );
    Ok(if turned { [h as f32, w as f32] } else { [w as f32, h as f32] })
}

/// コマを覆うように置いた画像
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    /// 画像の寸法（px）
    pub image: Point,
    /// 画像1pxの長さ（mm）
    pub scale: f32,
    /// コマの外接枠の左上（mm）
    pub corner: Point,
    /// 外接枠の左上に来る画像上の位置（px）
    pub start: Point,
    /// 外接枠に入る範囲（px）
    pub view: Point,
}

impl Fit {
    pub fn new(image: Point, clip: &Polygon, focus: Point, zoom: f32) -> Self {
        let [l, t, r, b] = clip.bounds();
        let scale = ((r - l) / image[0]).max((b - t) / image[1]) * zoom;
        let view = [(r - l) / scale, (b - t) / scale];
        // 注目点をコマの中心に寄せる。ただし画像の端より外は見せない
        let start = [0, 1].map(|i| (focus[i] * image[i] - view[i] / 2.0).clamp(0.0, (image[i] - view[i]).max(0.0)));
        Self { image, scale, corner: [l, t], start, view }
    }

    pub fn dpi(&self) -> f32 {
        25.4 / self.scale
    }

    /// コマの中心に来ている点（画像に対する割合）
    pub fn center(&self) -> Point {
        [0, 1].map(|i| (self.start[i] + self.view[i] / 2.0) / self.image[i])
    }

    /// 画像に対する割合を、ページ上の位置に変える
    pub fn to_page(&self, ratio: Point) -> Point {
        [0, 1].map(|i| self.corner[i] + (ratio[i] * self.image[i] - self.start[i]) * self.scale)
    }

    /// ページ上の位置を、画像に対する割合に変える
    pub fn to_image(&self, p: Point) -> Point {
        [0, 1].map(|i| ((p[i] - self.corner[i]) / self.scale + self.start[i]) / self.image[i])
    }

    /// 画像に対する割合の四角 [左, 上, 幅, 高さ] を、ページ上の [左, 上, 右, 下] に変える
    pub fn rect_to_page(&self, [x, y, w, h]: [f32; 4]) -> [f32; 4] {
        let [l, t] = self.to_page([x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)]);
        let [r, b] = self.to_page([(x + w).clamp(0.0, 1.0), (y + h).clamp(0.0, 1.0)]);
        [l, t, r, b]
    }

    /// 仕上がりで見えている範囲（画像に対する割合）[左, 上, 右, 下]
    pub fn visible(&self, clip: &Polygon, page: Point) -> [f32; 4] {
        let [l, t, r, b] = clip.bounds();
        let (from, to) = (self.to_image([l.max(0.0), t.max(0.0)]), self.to_image([r.min(page[0]), b.min(page[1])]));
        [from[0], from[1], to[0], to[1]]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_goes_to_the_center_and_back() {
        let clip = Polygon(vec![[10.0, 10.0], [110.0, 10.0], [110.0, 60.0], [10.0, 60.0]]);
        let f = Fit::new([2000.0, 2000.0], &clip, [0.5, 0.4], 1.0);
        let p = f.to_page([0.5, 0.4]);
        assert!((p[0] - 60.0).abs() < 0.01 && (p[1] - 35.0).abs() < 0.01, "{p:?}");
        let q = f.to_image(p);
        assert!((q[0] - 0.5).abs() < 0.001 && (q[1] - 0.4).abs() < 0.001, "{q:?}");
        assert!((f.center()[1] - 0.4).abs() < 0.001);
    }
}
