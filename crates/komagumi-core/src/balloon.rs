//! フキダシの大きさと形。

use std::f32::consts::TAU;

use crate::layout::{Point, Polygon};
use crate::manuscript::Shape;
use crate::scene::Segment;
use crate::text::Block;

/// トゲの先から先までの大きさに対する、内側の楕円の割合
const BURST_INNER: f32 = 0.74;
/// 雲のふくらみまで含めた大きさに対する、内側の楕円の割合
const CLOUD_INNER: f32 = 0.82;

/// 文字を収める内側の範囲（中心からの幅と高さの半分）
fn inner(shape: Shape, [rx, ry]: Point) -> Point {
    let k = match shape {
        Shape::Burst => BURST_INNER,
        Shape::Cloud => CLOUD_INNER,
        Shape::Ellipse | Shape::Box | Shape::None => 1.0,
    };
    [rx * k, ry * k]
}

/// 文字を囲む大きさ（中心からの幅と高さの半分）を求める
pub fn auto_radius(shape: Shape, block: &Block, size: f32) -> Point {
    let (w, h) = (block.width / 2.0, block.height / 2.0);
    match shape {
        Shape::None => [w, h],
        Shape::Box => [w + size * 0.6, h + size * 0.6],
        Shape::Ellipse | Shape::Burst | Shape::Cloud => {
            // 縦横比は文字のかたまりに合わせ、細くなりすぎないようにする
            let r = [(w + size * 0.5).max((h + size * 0.5) * 0.5), (h + size * 0.5).max((w + size * 0.5) * 0.5)];
            let k = corners(block).map(|[x, y]| (x / r[0]).hypot(y / r[1])).fold(0.0, f32::max);
            let grow = inner(shape, [1.0, 1.0])[0];
            [(r[0] * k + size * 0.45) / grow, (r[1] * k + size * 0.45) / grow]
        }
    }
}

fn corners(block: &Block) -> impl Iterator<Item = Point> + '_ {
    block.lines.iter().flat_map(|&[l, t, r, b]| [[l, t], [r, t], [l, b], [r, b]])
}

/// 文字がフキダシの内側をどれだけ使っているか。1を超えるとはみ出している
pub fn fullness(shape: Shape, r: Point, block: &Block) -> f32 {
    let r = inner(shape, r);
    corners(block)
        .map(|[x, y]| match shape {
            Shape::None => 0.0,
            Shape::Box => (x.abs() / r[0]).max(y.abs() / r[1]),
            Shape::Ellipse | Shape::Burst | Shape::Cloud => (x / r[0]).hypot(y / r[1]),
        })
        .fold(0.0, f32::max)
}

/// 文字がフキダシに収まっているか
pub fn contains(shape: Shape, r: Point, block: &Block) -> bool {
    fullness(shape, r, block) <= 1.0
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
        Shape::Ellipse => Some(ellipse([cx, cy], [rx, ry])),
        Shape::Burst => Some(burst([cx, cy], [rx, ry])),
        Shape::Cloud => Some(cloud([cx, cy], [rx, ry])),
    }
}

fn ellipse([cx, cy]: Point, [rx, ry]: Point) -> Vec<Segment> {
    use Segment::*;
    // 円を4本の3次ベジェで近似するときの定数
    let (kx, ky) = (rx * 0.552_285, ry * 0.552_285);
    vec![
        Move([cx, cy - ry]),
        Cubic([cx + kx, cy - ry], [cx + rx, cy - ky], [cx + rx, cy]),
        Cubic([cx + rx, cy + ky], [cx + kx, cy + ry], [cx, cy + ry]),
        Cubic([cx - kx, cy + ry], [cx - rx, cy + ky], [cx - rx, cy]),
        Cubic([cx - rx, cy - ky], [cx - kx, cy - ry], [cx, cy - ry]),
        Close,
    ]
}

/// 楕円の周を、間隔が`weights`の比になるように分ける角度。上から時計回り
fn divide([rx, ry]: Point, weights: &[f32]) -> Vec<f32> {
    const STEPS: usize = 720;
    let at = |i: usize| i as f32 / STEPS as f32 * TAU - TAU / 4.0;
    let mut lengths = vec![0.0];
    for i in 0..STEPS {
        let (a, b) = (at(i), at(i + 1));
        let step = (rx * (b.cos() - a.cos())).hypot(ry * (b.sin() - a.sin()));
        lengths.push(lengths[i] + step);
    }
    let scale = lengths[STEPS] / weights.iter().sum::<f32>();
    let mut goal = 0.0;
    weights
        .iter()
        .map(|w| {
            let i = lengths.partition_point(|l| *l < goal);
            goal += w * scale;
            at(i)
        })
        .collect()
}

/// 楕円の周の長さから、`spacing`（mm）ごとに置く数を決める
fn count([rx, ry]: Point, spacing: f32, min: usize, max: usize) -> usize {
    let around = TAU * ((rx * rx + ry * ry) / 2.0).sqrt();
    ((around / spacing).round() as usize).clamp(min, max)
}

/// 叫びのトゲ。機械的に見えないよう長さと間隔を変えるが、同じ大きさなら必ず同じ形にする
fn burst([cx, cy]: Point, r: Point) -> Vec<Segment> {
    const LENGTH: [f32; 7] = [1.0, 0.89, 0.97, 0.86, 1.0, 0.91, 0.94];
    const SPACE: [f32; 5] = [1.0, 1.25, 0.9, 1.15, 0.85];
    let valley = inner(Shape::Burst, r);
    let n = count(valley, 6.5, 14, 40);
    let weights: Vec<f32> = (0..n).map(|i| SPACE[i % SPACE.len()]).collect();
    let angles = divide(valley, &weights);
    // 谷と谷を結ぶ直線が、文字を収める楕円より内側に入らないようにする
    let valley = valley.map(|v| v * 1.05);
    let on = |[x, y]: Point, a: f32| [cx + x * a.cos(), cy + y * a.sin()];
    let mut out = Vec::new();
    for (i, &a) in angles.iter().enumerate() {
        let next = angles.get(i + 1).copied().unwrap_or(angles[0] + TAU);
        out.push(if i == 0 { Segment::Move(on(valley, a)) } else { Segment::Line(on(valley, a)) });
        let k = LENGTH[i % LENGTH.len()];
        out.push(Segment::Line(on([r[0] * k, r[1] * k], (a + next) / 2.0)));
    }
    out.push(Segment::Close);
    out
}

/// 考えごとの雲
fn cloud([cx, cy]: Point, r: Point) -> Vec<Segment> {
    const SPACE: [f32; 5] = [1.0, 1.35, 0.9, 1.2, 1.1];
    let base = inner(Shape::Cloud, r);
    let n = count(base, 12.0, 8, 24);
    let weights: Vec<f32> = (0..n).map(|i| SPACE[i % SPACE.len()]).collect();
    let angles = divide(base, &weights);
    // 3次ベジェは制御点までの4分の3だけふくらむ
    let bulge = 1.0 + (1.0 / CLOUD_INNER - 1.0) / 0.75;
    let on = |k: f32, a: f32| [cx + base[0] * k * a.cos(), cy + base[1] * k * a.sin()];
    let mut out = vec![Segment::Move(on(1.0, angles[0]))];
    for (i, &a) in angles.iter().enumerate() {
        let next = angles.get(i + 1).copied().unwrap_or(angles[0] + TAU);
        let step = next - a;
        out.push(Segment::Cubic(on(bulge, a + step * 0.08), on(bulge, next - step * 0.08), on(1.0, next)));
    }
    out.push(Segment::Close);
    out
}

/// `rect` [左, 上, 右, 下] の手前で止まるしっぽの先。顔なら口があるあたりの高さを狙う
pub fn tip_before(shape: Shape, center: Point, r: Point, rect: [f32; 4], clip: &Polygon) -> Point {
    let [left, top, right, bottom] = rect;
    // 大きな顔ほど、近いと目元にかかって見えるので空ける。フキダシが近くて描けないときは詰める
    let wide = ((right - left).min(bottom - top) * 0.12).clamp(1.0, 4.0);
    let tip = stop_before(center, rect, wide, clip);
    if tail(shape, center, r, tip).is_some() { tip } else { stop_before(center, rect, 1.0, clip) }
}

/// 四角の `gap`（mm）手前の点
fn stop_before([cx, cy]: Point, [l, t, r, b]: [f32; 4], gap: f32, clip: &Polygon) -> Point {
    let aim = [(l + r) / 2.0, t + (b - t) * 0.7];
    let d = [aim[0] - cx, aim[1] - cy];
    // 中心から狙いまでのうち、四角に入る所の割合。中心が四角の中にあれば、手前がないので狙いをそのまま返す
    let enter = |from: f32, d: f32, low: f32, high: f32| {
        if from < low {
            (low - from) / d
        } else if from > high {
            (high - from) / d
        } else {
            0.0
        }
    };
    let k = enter(cx, d[0], l - gap, r + gap).max(enter(cy, d[1], t - gap, b + gap));
    if k <= 0.0 {
        return aim;
    }
    // コマの外からしっぽを伸ばすときは、コマに入った所まで進める
    let at = |i: u16| {
        let k = k + (1.0 - k) * f32::from(i) / 20.0;
        [cx + d[0] * k, cy + d[1] * k]
    };
    (0..=20).map(at).find(|p| clip.contains(*p)).unwrap_or(at(0))
}

/// しっぽ。先がフキダシの中にあるときは描けないので`None`
pub fn tail(shape: Shape, [cx, cy]: Point, r: Point, tip: Point) -> Option<Vec<Vec<Segment>>> {
    use Segment::*;
    let [rx, ry] = r;
    let d = [tip[0] - cx, tip[1] - cy];
    // 中心から先までのうち、フキダシの縁にあたる割合
    let edge = match shape {
        Shape::None => return None,
        Shape::Box => 1.0 / (d[0].abs() / rx).max(d[1].abs() / ry),
        Shape::Ellipse | Shape::Burst | Shape::Cloud => 1.0 / (d[0] / rx).hypot(d[1] / ry),
    };
    if !edge.is_finite() || edge >= 0.95 {
        return None;
    }
    let len = d[0].hypot(d[1]);
    if shape == Shape::Cloud {
        // 考えごとは、話す人に向かって小さくなる泡にする
        let gap = len * (1.0 - edge);
        let largest = (rx.min(ry) * 0.2).clamp(0.8, 3.5).min(gap * 0.19);
        let bubble = |t: f32, k: f32| {
            let t = edge + (1.0 - edge) * t;
            let r = largest * k;
            ellipse([cx + d[0] * t, cy + d[1] * t], [r * 1.15, r])
        };
        return Some(vec![bubble(0.25, 1.0), bubble(0.62, 0.65), bubble(0.92, 0.4)]);
    }
    let half = (rx.min(ry) * 0.24).clamp(1.2, 4.5);
    let n = [-d[1] / len * half, d[0] / len * half];
    // 根元はフキダシの内側に隠す
    let root = edge * 0.8 * inner(shape, [1.0, 1.0])[0];
    let base = [cx + d[0] * root, cy + d[1] * root];
    // 両側を同じ向きに少しふくらませて、手描きに近い曲線にする
    let mid = |s: f32| {
        let t = (edge + 1.0) / 2.0;
        [cx + d[0] * t + n[0] * (s * 0.35 + 0.25), cy + d[1] * t + n[1] * (s * 0.35 + 0.25)]
    };
    Some(vec![vec![
        Move([base[0] + n[0], base[1] + n[1]]),
        Quad(mid(1.0), tip),
        Quad(mid(-1.0), [base[0] - n[0], base[1] - n[1]]),
        Close,
    ]])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::flatten;
    use crate::text::tests::{fonts, setting};
    use crate::text::{Setting, Wrap, vertical_block};

    const ROUND: [Shape; 3] = [Shape::Ellipse, Shape::Burst, Shape::Cloud];

    #[test]
    fn automatic_size_always_holds_the_text() {
        let fonts = fonts();
        let setting = Setting { wrap: Wrap::Never, ..setting(&fonts) };
        for text in [
            "あ",
            "え\nっ",
            "「コマ割り」も、\nセリフの位置も、\nぜんぶAIに\nまかせたら……",
            "とてもとてもとても長い一行のセリフ",
            "｜麺《めん》が\nのびる",
        ] {
            let b = vertical_block(&setting, text);
            for shape in [Shape::Ellipse, Shape::Box, Shape::Burst, Shape::Cloud] {
                let r = auto_radius(shape, &b, 5.0);
                assert!(contains(shape, r, &b), "{text} {shape:?}");
                // 余白（文字の6割）を超えて縮めると、はみ出しと判定される
                let cut = 3.1 / inner(shape, [1.0, 1.0])[0];
                assert!(!contains(shape, [r[0] - cut, r[1] - cut], &b), "{text} {shape:?}");
                // 実際に描く形の中に、文字の四隅がある
                let outline = flatten(&body(shape, [0.0, 0.0], r).unwrap());
                assert!(corners(&b).all(|p| outline.contains(p)), "{text} {shape:?}");
            }
        }
    }

    #[test]
    fn shapes_stay_within_their_size() {
        for shape in ROUND {
            for r in [[10.0, 10.0], [12.0, 30.0], [40.0, 15.0]] {
                let [l, t, right, b] = flatten(&body(shape, [50.0, 50.0], r).unwrap()).bounds();
                let (w, h) = ((right - l) / 2.0, (b - t) / 2.0);
                assert!(w <= r[0] * 1.02 && h <= r[1] * 1.02, "{shape:?} {r:?} {w} {h}");
                assert!(w >= r[0] * 0.85 && h >= r[1] * 0.85, "{shape:?} {r:?} {w} {h}");
            }
        }
    }

    #[test]
    fn a_tail_stops_before_the_face() {
        let square = |s: f32| Polygon(vec![[-s, -s], [s, -s], [s, s], [-s, s]]);
        let face = [-10.0, -10.0, 10.0, 10.0];
        let tip = |from, clip| tip_before(Shape::Ellipse, from, [8.0, 8.0], face, &square(clip));
        for from in [[60.0, 0.0], [-60.0, 20.0], [0.0, 70.0], [50.0, -50.0]] {
            let [x, y] = tip(from, 100.0);
            let out = (x.abs() - 10.0).max(y.abs() - 10.0);
            assert!((2.3..2.5).contains(&out), "{from:?} {x} {y}");
        }
        // 真横からは口の高さに寄る
        assert!(tip([60.0, 4.0], 100.0)[1] > 3.9);
        // 近いときは、詰めてでも描く
        assert!((tip([20.0, 0.0], 100.0)[0] - 11.0).abs() < 0.1);
        // 顔がコマの端に接していても、先はコマの中に入る
        assert!(square(10.0).contains(tip([60.0, 0.0], 10.0)));
    }

    #[test]
    fn tail_needs_a_tip_outside() {
        for shape in ROUND {
            assert!(tail(shape, [0.0, 0.0], [10.0, 10.0], [3.0, 3.0]).is_none());
            assert!(tail(shape, [0.0, 0.0], [10.0, 10.0], [0.0, 0.0]).is_none());
            assert!(tail(shape, [0.0, 0.0], [10.0, 10.0], [0.0, 20.0]).is_some());
        }
    }
}
