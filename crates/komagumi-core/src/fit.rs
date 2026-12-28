//! 画像をコマに合わせる計算と、合わせた結果への注意。画像の中身は読まず、寸法だけを使う。

use crate::layout::{Point, Polygon};
use crate::manuscript::Keepout;

/// 印刷で粗く見え始める目安
const MIN_DPI: f32 = 200.0;
/// `focus` とコマの中心のずれを、見えている範囲に対してどこまで黙って許すか
const FOCUS_SLACK: f32 = 0.1;
/// 切れたとみなさない誤差（mm）
const TOLERANCE: f32 = 0.1;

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

    /// 画像に対する割合を、ページ上の位置に変える
    pub fn to_page(&self, ratio: Point) -> Point {
        [0, 1].map(|i| self.corner[i] + (ratio[i] * self.image[i] - self.start[i]) * self.scale)
    }

    /// ページ上の位置を、画像に対する割合に変える
    fn to_image(self, p: Point) -> Point {
        [0, 1].map(|i| ((p[i] - self.corner[i]) / self.scale + self.start[i]) / self.image[i])
    }

    /// `page` は仕上がり寸法
    pub fn warnings(
        &self,
        panel: &str,
        clip: &Polygon,
        focus: Point,
        zoom: f32,
        keepout: &[Keepout],
        page: Point,
    ) -> Vec<String> {
        let mut out = Vec::new();
        out.extend(self.focus_warning(panel, clip, focus, page));
        out.extend(keepout.iter().filter_map(|k| self.keepout_warning(panel, clip, k, page)));
        out.extend(self.resolution_warning(panel, zoom));
        out
    }

    fn focus_warning(&self, panel: &str, clip: &Polygon, focus: Point, page: Point) -> Option<String> {
        let shown = [0, 1].map(|i| (self.start[i] + self.view[i] / 2.0) / self.image[i]);
        let far = [0, 1].iter().any(|&i| (focus[i] - shown[i]).abs() * self.image[i] > self.view[i] * FOCUS_SLACK);
        if !far {
            return None;
        }
        let [l, t, r, b] = clip.bounds();
        let (from, to) = (self.to_image([l.max(0.0), t.max(0.0)]), self.to_image([r.min(page[0]), b.min(page[1])]));
        Some(format!(
            "{panel}: 画像の端に達したため、focus = [{:.2}, {:.2}] をコマの中心に置けません。\
             見えているのは画像の横{:.2}〜{:.2}、縦{:.2}〜{:.2}です。\
             動かすには zoom を上げてください。このままでよければ focus = [{:.2}, {:.2}] と書いてください",
            focus[0], focus[1], from[0], to[0], from[1], to[1], shown[0], shown[1]
        ))
    }

    fn keepout_warning(&self, panel: &str, clip: &Polygon, keepout: &Keepout, page: Point) -> Option<String> {
        let [x, y, w, h] = keepout.rect;
        let [l, t] = self.to_page([x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)]);
        let [r, b] = self.to_page([(x + w).clamp(0.0, 1.0), (y + h).clamp(0.0, 1.0)]);
        // 誤差のぶんだけ小さくして調べる
        let (l, t, r, b) = (l + TOLERANCE, t + TOLERANCE, r - TOLERANCE, b - TOLERANCE);
        let on_page = l >= 0.0 && t >= 0.0 && r <= page[0] && b <= page[1];
        if on_page && [[l, t], [r, t], [r, b], [l, b]].iter().all(|p| clip.contains(*p)) {
            return None;
        }
        Some(format!(
            "{panel}: keepout「{}」がコマかページの端で切れています。\
             focus を寄せる、zoom を下げる、コマを広げる、bleed を外す、のどれかで直してください",
            keepout.label
        ))
    }

    fn resolution_warning(&self, panel: &str, zoom: f32) -> Option<String> {
        let dpi = self.dpi();
        // 表示は1dpi単位なので、丸めて目安に届くものは注意しない
        if dpi.round() >= MIN_DPI {
            return None;
        }
        let [w, h] = self.image.map(|v| (v * MIN_DPI / dpi - 0.01).ceil());
        // 切り捨てて、書いたとおりにすれば必ず足りるようにする
        let enough = (zoom * dpi / MIN_DPI * 100.0 + 0.01).floor() / 100.0;
        let smaller = if enough >= 1.0 {
            format!("zoom を{enough:.2}以下に下げるか、")
        } else {
            format!("コマを今の{:.0}%以下に小さくするか、", (dpi / MIN_DPI * 100.0 + 0.01).floor())
        };
        Some(format!(
            "{panel}: 画像の解像度が低めです（仕上がりで約{dpi:.0}dpi、目安は{MIN_DPI:.0}dpi以上）。\
             {smaller}{w:.0}×{h:.0}px以上の画像に替えてください"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: Point = [182.0, 257.0];

    fn rect(l: f32, t: f32, r: f32, b: f32) -> Polygon {
        Polygon(vec![[l, t], [r, t], [r, b], [l, b]])
    }

    fn warnings(image: Point, clip: &Polygon, focus: Point, zoom: f32, keepout: &[Keepout]) -> Vec<String> {
        Fit::new(image, clip, focus, zoom).warnings("p1", clip, focus, zoom, keepout, PAGE)
    }

    fn hand(top: f32) -> [Keepout; 1] {
        [Keepout { label: "手".into(), rect: [0.4, top, 0.1, 0.1] }]
    }

    #[test]
    fn focus_goes_to_the_center_and_back() {
        let clip = rect(10.0, 10.0, 110.0, 60.0);
        let f = Fit::new([2000.0, 2000.0], &clip, [0.5, 0.4], 1.0);
        let p = f.to_page([0.5, 0.4]);
        assert!((p[0] - 60.0).abs() < 0.01 && (p[1] - 35.0).abs() < 0.01, "{p:?}");
        let q = f.to_image(p);
        assert!((q[0] - 0.5).abs() < 0.001 && (q[1] - 0.4).abs() < 0.001, "{q:?}");
    }

    #[test]
    fn stopped_focus_is_reported_and_the_suggestion_is_quiet() {
        let clip = rect(10.0, 10.0, 110.0, 60.0);
        let w = warnings([2000.0, 2000.0], &clip, [0.5, 0.0], 1.0, &[]);
        assert!(w.len() == 1 && w[0].contains("focus = [0.50, 0.25] と書いて"), "{w:?}");
        assert!(warnings([2000.0, 2000.0], &clip, [0.5, 0.25], 1.0, &[]).is_empty());
    }

    #[test]
    fn keepout_cut_by_the_trim_or_a_slanted_edge_is_reported() {
        // 上の断ち切り。画像の上端5mmは紙の外に出る
        let bleed = rect(10.0, -5.0, 110.0, 45.0);
        let w = warnings([2000.0, 2000.0], &bleed, [0.5, 0.25], 1.0, &hand(0.02));
        assert!(w.len() == 1 && w[0].contains("手"), "{w:?}");
        assert!(warnings([2000.0, 2000.0], &bleed, [0.5, 0.25], 1.0, &hand(0.06)).is_empty());

        let slanted = Polygon(vec![[10.0, 10.0], [110.0, 10.0], [110.0, 20.0], [10.0, 60.0]]);
        assert_eq!(warnings([2000.0, 2000.0], &slanted, [0.5, 0.25], 1.0, &hand(0.38)).len(), 1);
    }

    #[test]
    fn low_resolution_comes_with_a_size_that_is_enough() {
        let clip = rect(0.0, 0.0, 127.0, 127.0);
        let w = warnings([500.0, 500.0], &clip, [0.5, 0.5], 1.0, &[]);
        assert!(w.len() == 1 && w[0].contains("1000×1000px") && w[0].contains("50%"), "{w:?}");
        assert!(warnings([1000.0, 1000.0], &clip, [0.5, 0.5], 1.0, &[]).is_empty());
        let w = warnings([1500.0, 1500.0], &clip, [0.5, 0.5], 2.0, &[]);
        assert!(w.len() == 1 && w[0].contains("zoom を1.50以下"), "{w:?}");
    }
}
