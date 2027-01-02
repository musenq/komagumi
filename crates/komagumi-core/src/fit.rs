//! 画像をコマに合わせる計算。画像の中身は読まず、寸法だけを使う（中身を調べるのは `figure.rs`）。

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
    /// 外接枠の左上に来る画像上の位置（px）。左右反転するときは、反転したあとの画像で測る
    pub start: Point,
    /// 外接枠に入る範囲（px）
    pub view: Point,
    /// 左右反転するか。割合で表す位置は、いつも反転する前の画像で測る
    pub flip: bool,
}

impl Fit {
    pub fn new(image: Point, clip: &Polygon, focus: Point, zoom: f32, flip: bool) -> Self {
        let focus = mirror(focus, flip);
        let [l, t, r, b] = clip.bounds();
        let scale = ((r - l) / image[0]).max((b - t) / image[1]) * zoom;
        let view = [(r - l) / scale, (b - t) / scale];
        // 注目点をコマの中心に寄せる。ただし画像の端より外は見せない
        let start = [0, 1].map(|i| (focus[i] * image[i] - view[i] / 2.0).clamp(0.0, (image[i] - view[i]).max(0.0)));
        Self { image, scale, corner: [l, t], start, view, flip }
    }

    /// `area` を覆う絵を、仕上がりで `dpi` にするのに要る寸法（px）。縦横比は `area` と同じ
    pub fn needed(area: &Polygon, zoom: f32, dpi: f32) -> [u32; 2] {
        let [l, t, r, b] = area.bounds();
        // 誤差で1px大きくしない
        [r - l, b - t].map(|mm| (mm * zoom * dpi / 25.4 - 0.01).ceil().max(1.0) as u32)
    }

    /// 切り抜いた絵を、左上が `origin` になるように置く。`clip` の外は使わない
    ///
    /// 見える所がなければ、`view` が0以下になる
    pub fn placed(image: Point, origin: Point, scale: f32, flip: bool, clip: &Polygon) -> Self {
        let [l, t, r, b] = clip.bounds();
        let corner = [origin[0].max(l), origin[1].max(t)];
        let end = [(origin[0] + image[0] * scale).min(r), (origin[1] + image[1] * scale).min(b)];
        let start = [0, 1].map(|i| (corner[i] - origin[i]) / scale);
        Self { image, scale, corner, start, view: [0, 1].map(|i| (end[i] - corner[i]) / scale), flip }
    }

    /// 切り取る前の絵の左上が来る、ページ上の位置
    pub fn origin(&self) -> Point {
        [0, 1].map(|i| self.corner[i] - self.start[i] * self.scale)
    }

    /// コマと画像の形の違いだけで、画像の幅と高さがどれだけ残るか（割合）。`zoom` で寄った分は数えない
    pub fn kept(&self, zoom: f32) -> Point {
        [0, 1].map(|i| (self.view[i] * zoom / self.image[i]).min(1.0))
    }

    pub fn dpi(&self) -> f32 {
        25.4 / self.scale
    }

    /// コマの中心に来ている点（画像に対する割合）
    pub fn center(&self) -> Point {
        mirror([0, 1].map(|i| (self.start[i] + self.view[i] / 2.0) / self.image[i]), self.flip)
    }

    /// 画像に対する割合を、ページ上の位置に変える
    pub fn to_page(&self, ratio: Point) -> Point {
        let ratio = mirror(ratio, self.flip);
        [0, 1].map(|i| self.corner[i] + (ratio[i] * self.image[i] - self.start[i]) * self.scale)
    }

    /// ページ上の位置を、画像に対する割合に変える
    pub fn to_image(&self, p: Point) -> Point {
        mirror([0, 1].map(|i| ((p[i] - self.corner[i]) / self.scale + self.start[i]) / self.image[i]), self.flip)
    }

    /// コマの中心に置く点を、画像の端より外が見えない範囲に収める
    fn keep_inside(&self, focus: Point) -> Point {
        [0, 1].map(|i| {
            let half = (self.view[i] / self.image[i] / 2.0).min(0.5);
            focus[i].clamp(half, 1.0 - half)
        })
    }

    fn middle(&self) -> Point {
        [0, 1].map(|i| self.corner[i] + self.view[i] * self.scale / 2.0)
    }

    /// 絵をページ上で `by`（mm）だけ動かすときの `focus`
    pub fn moved(&self, by: Point) -> Point {
        let middle = self.middle();
        self.keep_inside(self.to_image([middle[0] - by[0], middle[1] - by[1]]))
    }

    /// 画像に対する割合の四角 [左, 上, 幅, 高さ] を、ページ上の [左, 上, 右, 下] に変える
    pub fn rect_to_page(&self, [x, y, w, h]: [f32; 4]) -> [f32; 4] {
        let [l, t] = self.to_page([x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)]);
        let [r, b] = self.to_page([(x + w).clamp(0.0, 1.0), (y + h).clamp(0.0, 1.0)]);
        [l.min(r), t, l.max(r), b]
    }

    /// ページ上の [左, 上, 右, 下] を、画像に対する割合の四角 [左, 上, 幅, 高さ] に変える。画像の外は切る
    pub fn rect_to_image(&self, [l, t, r, b]: [f32; 4]) -> [f32; 4] {
        let [a, b] = [self.to_image([l, t]), self.to_image([r, b])].map(|p| p.map(|v| v.clamp(0.0, 1.0)));
        [a[0].min(b[0]), a[1], (b[0] - a[0]).abs(), b[1] - a[1]]
    }

    /// 仕上がりで見えている範囲（画像に対する割合）[左, 上, 右, 下]
    pub fn visible(&self, clip: &Polygon, page: Point) -> [f32; 4] {
        let [l, t, r, b] = clip.bounds();
        let (from, to) = (self.to_image([l.max(0.0), t.max(0.0)]), self.to_image([r.min(page[0]), b.min(page[1])]));
        [from[0].min(to[0]), from[1], from[0].max(to[0]), to[1]]
    }
}

fn mirror([x, y]: Point, flip: bool) -> Point {
    [if flip { 1.0 - x } else { x }, y]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_goes_to_the_center_and_back() {
        let clip = Polygon(vec![[10.0, 10.0], [110.0, 10.0], [110.0, 60.0], [10.0, 60.0]]);
        let f = Fit::new([2000.0, 2000.0], &clip, [0.5, 0.4], 1.0, false);
        let p = f.to_page([0.5, 0.4]);
        assert!((p[0] - 60.0).abs() < 0.01 && (p[1] - 35.0).abs() < 0.01, "{p:?}");
        let q = f.to_image(p);
        assert!((q[0] - 0.5).abs() < 0.001 && (q[1] - 0.4).abs() < 0.001, "{q:?}");
        assert!((f.center()[1] - 0.4).abs() < 0.001);
    }

    #[test]
    fn a_flipped_image_is_measured_as_the_original() {
        let clip = Polygon(vec![[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]]);
        let near = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01);
        let f = Fit::new([2000.0, 1000.0], &clip, [0.3, 0.5], 1.0, true);
        assert!(near(&f.center(), &[0.3, 0.5]) && near(&f.to_page([0.3, 0.5]), &[50.0, 50.0]), "{f:?}");
        // 元の画像で左にあるものは、右に出る
        assert!(near(&f.rect_to_page([0.1, 0.0, 0.1, 1.0]), &[70.0, 0.0, 90.0, 100.0]));
        assert!(near(&f.visible(&clip, [100.0, 100.0]), &[0.05, 0.0, 0.55, 1.0]));
        assert!(near(&f.to_image(f.to_page([0.12, 0.7])), &[0.12, 0.7]));
    }
}
