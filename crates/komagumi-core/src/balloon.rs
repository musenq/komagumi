//! フキダシの大きさと形。

use crate::layout::Point;
use crate::manuscript::Shape;
use crate::scene::Segment;
use crate::text::Block;

/// 文字を囲む大きさ（中心からの幅と高さの半分）を求める
pub fn auto_radius(shape: Shape, block: &Block, size: f32) -> Point {
    let (w, h) = (block.width / 2.0, block.height / 2.0);
    match shape {
        Shape::None => [w, h],
        Shape::Box => [w + size * 0.6, h + size * 0.6],
        Shape::Ellipse => {
            // 縦横比は文字のかたまりに合わせ、細くなりすぎないようにする
            let r = [(w + size * 0.5).max((h + size * 0.5) * 0.5), (h + size * 0.5).max((w + size * 0.5) * 0.5)];
            let k = corners(block).map(|[x, y]| (x / r[0]).hypot(y / r[1])).fold(0.0, f32::max);
            [r[0] * k + size * 0.45, r[1] * k + size * 0.45]
        }
    }
}

fn corners(block: &Block) -> impl Iterator<Item = Point> + '_ {
    block.lines.iter().flat_map(|&[l, t, r, b]| [[l, t], [r, t], [l, b], [r, b]])
}

/// 文字がフキダシに収まっているか
pub fn contains(shape: Shape, r: Point, block: &Block) -> bool {
    corners(block).all(|[x, y]| match shape {
        Shape::None => true,
        Shape::Box => x.abs() <= r[0] && y.abs() <= r[1],
        Shape::Ellipse => (x / r[0]).hypot(y / r[1]) <= 1.0,
    })
}

pub fn body(shape: Shape, [cx, cy]: Point, [rx, ry]: Point) -> Option<Vec<Segment>> {
    use Segment::*;
    match shape {
        Shape::None => None,
        Shape::Box => Some(vec![
            Move([cx - rx, cy - ry]),
            Line([cx + rx, cy - ry]),
            Line([cx + rx, cy + ry]),
            Line([cx - rx, cy + ry]),
            Close,
        ]),
        Shape::Ellipse => {
            // 円を4本の3次ベジェで近似するときの定数
            let (kx, ky) = (rx * 0.552_285, ry * 0.552_285);
            Some(vec![
                Move([cx, cy - ry]),
                Cubic([cx + kx, cy - ry], [cx + rx, cy - ky], [cx + rx, cy]),
                Cubic([cx + rx, cy + ky], [cx + kx, cy + ry], [cx, cy + ry]),
                Cubic([cx - kx, cy + ry], [cx - rx, cy + ky], [cx - rx, cy]),
                Cubic([cx - rx, cy - ky], [cx - kx, cy - ry], [cx, cy - ry]),
                Close,
            ])
        }
    }
}

/// しっぽ。先がフキダシの中にあるときは描けないので`None`
pub fn tail(shape: Shape, [cx, cy]: Point, [rx, ry]: Point, tip: Point) -> Option<Vec<Segment>> {
    use Segment::*;
    let d = [tip[0] - cx, tip[1] - cy];
    // 中心から先までのうち、フキダシの縁にあたる割合
    let edge = match shape {
        Shape::None => return None,
        Shape::Box => 1.0 / (d[0].abs() / rx).max(d[1].abs() / ry),
        Shape::Ellipse => 1.0 / (d[0] / rx).hypot(d[1] / ry),
    };
    if !edge.is_finite() || edge >= 0.95 {
        return None;
    }
    let len = d[0].hypot(d[1]);
    let half = (rx.min(ry) * 0.24).clamp(1.2, 4.5);
    let n = [-d[1] / len * half, d[0] / len * half];
    // 根元はフキダシの内側に隠す
    let root = edge * 0.8;
    let base = [cx + d[0] * root, cy + d[1] * root];
    // 両側を同じ向きに少しふくらませて、手描きに近い曲線にする
    let mid = |s: f32| {
        let t = (edge + 1.0) / 2.0;
        [cx + d[0] * t + n[0] * (s * 0.35 + 0.25), cy + d[1] * t + n[1] * (s * 0.35 + 0.25)]
    };
    Some(vec![
        Move([base[0] + n[0], base[1] + n[1]]),
        Quad(mid(1.0), tip),
        Quad(mid(-1.0), [base[0] - n[0], base[1] - n[1]]),
        Close,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::Fonts;
    use crate::text::vertical_block;

    #[test]
    fn automatic_size_always_holds_the_text() {
        let mut fonts = Fonts::default();
        let i = fonts.load("antique", std::path::Path::new(".")).unwrap();
        for text in [
            "あ",
            "え\nっ",
            "「コマ割り」も、\nセリフの位置も、\nぜんぶAIに\nまかせたら……",
            "とてもとてもとても長い一行のセリフ",
        ] {
            let b = vertical_block(&fonts.list[i], text, 5.0, 1.4);
            for shape in [Shape::Ellipse, Shape::Box] {
                let r = auto_radius(shape, &b, 5.0);
                assert!(contains(shape, r, &b), "{text} {shape:?}");
                // 余白（文字の6割）を超えて縮めると、はみ出しと判定される
                assert!(!contains(shape, [r[0] - 3.1, r[1] - 3.1], &b), "{text} {shape:?}");
            }
        }
    }

    #[test]
    fn tail_needs_a_tip_outside() {
        assert!(tail(Shape::Ellipse, [0.0, 0.0], [10.0, 10.0], [3.0, 3.0]).is_none());
        assert!(tail(Shape::Ellipse, [0.0, 0.0], [10.0, 10.0], [0.0, 0.0]).is_none());
        assert!(tail(Shape::Ellipse, [0.0, 0.0], [10.0, 10.0], [0.0, 20.0]).is_some());
    }
}
