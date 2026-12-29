//! フキダシの大きさと形。

use std::f32::consts::TAU;

use crate::layout::{Point, Polygon};
use crate::manuscript::Shape;
use crate::scene::Segment;
use crate::text::Block;

/// 描く形
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Form {
    pub shape: Shape,
    /// 四角の、角の丸みの半径（mm）
    pub corner: f32,
    /// 四角の、文字と線の間の余白 [横, 縦]（mm）。大きさを文字から決めるときに使う
    pub padding: Option<[f32; 2]>,
    /// 内側にもう1本引く線のために、文字を離す幅（mm）
    pub inset: f32,
}

impl From<Shape> for Form {
    fn from(shape: Shape) -> Self {
        Self { shape, corner: 0.0, padding: None, inset: 0.0 }
    }
}

impl Form {
    /// 縁から `inset` だけ内側の形と、その幅と高さの半分
    fn inside(self, r: Point) -> (Self, Point) {
        let corner = (self.corner - self.inset).max(0.0);
        (Self { corner, inset: 0.0, ..self }, r.map(|v| (v - self.inset).max(0.1)))
    }
}

/// 置いた形。中心と、幅と高さの半分
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub form: Form,
    pub center: Point,
    pub radius: Point,
}

/// 中心からの幅と高さの半分が `r` の四角に入る、角の丸み
fn rounding(corner: f32, r: Point) -> f32 {
    corner.min(r[0]).min(r[1]).max(0.0)
}

/// 角の丸い四角の縁までに対する、中心からの近さ。1を超えると外
fn box_reach([x, y]: Point, r: Point, corner: f32) -> f32 {
    let c = rounding(corner, r);
    let straight = (x.abs() / r[0]).max(y.abs() / r[1]);
    let [dx, dy] = [x.abs() - (r[0] - c), y.abs() - (r[1] - c)];
    if c > 0.0 && dx > 0.0 && dy > 0.0 { straight.max(dx.hypot(dy) / c) } else { straight }
}

/// トゲの先から先までの大きさに対する、内側の楕円の割合
const BURST_INNER: f32 = 0.74;
/// しっぽの先が相手の縁にかかってよい深さ（相手の大きさに対する割合）
const EDGE: f32 = 0.1;
/// 短くても、しっぽだと分かる長さ（mm）
const SHORTEST: f32 = 1.0;
/// ひと目でしっぽに見える長さ（mm）
const CLEAR: f32 = 2.5;
/// 泡のしっぽが、ひと目で泡に見える長さ（mm）
const CLEAR_BUBBLES: f32 = 4.5;
/// 雲のふくらみまで含めた大きさに対する、内側の楕円の割合
const CLOUD_INNER: f32 = 0.82;
/// ゆれた線の山までの大きさに対する、内側の楕円の割合
const WAVY_INNER: f32 = 0.87;
/// フラッシュの線の先までの大きさに対する、内側の楕円の割合
const FLASH_INNER: f32 = 0.7;

/// 文字を収める内側の範囲（中心からの幅と高さの半分）
fn inner(shape: Shape, [rx, ry]: Point) -> Point {
    let k = match shape {
        Shape::Burst => BURST_INNER,
        Shape::Cloud => CLOUD_INNER,
        Shape::Wavy => WAVY_INNER,
        Shape::Flash => FLASH_INNER,
        Shape::Ellipse | Shape::Box | Shape::None => 1.0,
    };
    [rx * k, ry * k]
}

/// 文字を囲む大きさ（中心からの幅と高さの半分）を求める
pub fn auto_radius(form: Form, block: &Block, size: f32) -> Point {
    let bare = Form { corner: (form.corner - form.inset).max(0.0), inset: 0.0, ..form };
    bare_radius(bare, block, size).map(|v| v + form.inset)
}

fn bare_radius(form: Form, block: &Block, size: f32) -> Point {
    let (w, h) = (block.width / 2.0, block.height / 2.0);
    let shape = form.shape;
    match shape {
        Shape::None => [w, h],
        Shape::Box if let Some([across, down]) = form.padding => {
            // 書いてあるとおりに空ける。丸い角に文字がかかるときだけ、かからない所まで広げる
            let grown = |i: i32| [w + across + 0.1 * i as f32, h + down + 0.1 * i as f32];
            (0..400).map(grown).find(|r| fullness(form, *r, block) <= 0.9999).unwrap_or(grown(400))
        }
        Shape::Box => {
            // 角が丸いときは、角の文字が欠けない所まで広げる
            let grown = |i: i32| [w, h].map(|v| v + size * 0.6 * 1.05f32.powi(i));
            (0..80).map(grown).find(|r| fullness(form, *r, block) <= 0.99).unwrap_or(grown(80))
        }
        Shape::Ellipse | Shape::Burst | Shape::Cloud | Shape::Wavy | Shape::Flash => {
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
pub fn fullness(form: Form, r: Point, block: &Block) -> f32 {
    let (form, r) = form.inside(r);
    let r = inner(form.shape, r);
    corners(block)
        .map(|[x, y]| match form.shape {
            Shape::None => 0.0,
            Shape::Box => box_reach([x, y], r, form.corner),
            _ => (x / r[0]).hypot(y / r[1]),
        })
        .fold(0.0, f32::max)
}

/// 文字がフキダシに収まっているか
pub fn contains(form: Form, r: Point, block: &Block) -> bool {
    fullness(form, r, block) <= 1.0
}

pub fn body(form: Form, [cx, cy]: Point, [rx, ry]: Point) -> Option<Vec<Segment>> {
    use Segment::*;
    let corner = rounding(form.corner, [rx, ry]);
    match form.shape {
        Shape::None => None,
        Shape::Box if corner > 0.0 => Some(rounded([cx, cy], [rx, ry], corner)),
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
        Shape::Wavy => Some(wavy([cx, cy], [rx, ry])),
        Shape::Flash => Some(flash([cx, cy], [rx, ry])),
    }
}

/// 本体の線の内側に引く、もう1本の線の形。`by`（mm）だけ内側に置く。フラッシュには線がない
pub fn inner_body(form: Form, center: Point, r: Point, by: f32) -> Option<Vec<Segment>> {
    let small = r.map(|v| v - by);
    if form.shape == Shape::Flash || small.iter().any(|v| *v <= 0.5) {
        return None;
    }
    if form.shape == Shape::Box {
        return body(Form { corner: (form.corner - by).max(0.0), ..form }, center, small);
    }
    // 山や谷の数が変わらないよう、本体の形をそのまま縮める
    let near = |p: Point| [0, 1].map(|i| center[i] + (p[i] - center[i]) * small[i] / r[i]);
    let shrunk = body(form, center, r)?.into_iter().map(|s| match s {
        Segment::Move(p) => Segment::Move(near(p)),
        Segment::Line(p) => Segment::Line(near(p)),
        Segment::Quad(a, p) => Segment::Quad(near(a), near(p)),
        Segment::Cubic(a, b, p) => Segment::Cubic(near(a), near(b), near(p)),
        Segment::Close => Segment::Close,
    });
    Some(shrunk.collect())
}

/// 円を4本の3次ベジェで近似するときの定数
const ARC: f32 = 0.552_285;

/// 角の丸い四角
fn rounded([cx, cy]: Point, [rx, ry]: Point, c: f32) -> Vec<Segment> {
    use Segment::*;
    let (l, t, r, b, k) = (cx - rx, cy - ry, cx + rx, cy + ry, c * (1.0 - ARC));
    vec![
        Move([l + c, t]),
        Line([r - c, t]),
        Cubic([r - k, t], [r, t + k], [r, t + c]),
        Line([r, b - c]),
        Cubic([r, b - k], [r - k, b], [r - c, b]),
        Line([l + c, b]),
        Cubic([l + k, b], [l, b - k], [l, b - c]),
        Line([l, t + c]),
        Cubic([l, t + k], [l + k, t], [l + c, t]),
        Close,
    ]
}

fn ellipse([cx, cy]: Point, [rx, ry]: Point) -> Vec<Segment> {
    use Segment::*;
    let (kx, ky) = (rx * ARC, ry * ARC);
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

/// ゆれた線。ふくらみの大きさと間隔を少しずつ変える
fn wavy([cx, cy]: Point, r: Point) -> Vec<Segment> {
    const SPACE: [f32; 5] = [1.0, 1.2, 0.85, 1.1, 0.9];
    /// 曲線を引く点の、縁に対する割合。曲線はこの点までは届かず、0.9〜1の間でゆれる
    const CREST: [f32; 3] = [1.055, 1.03, 1.045];
    const VALLEY: f32 = 0.86;
    let n = count(r, 11.0, 8, 26);
    let weights: Vec<f32> = (0..n * 2).map(|i| SPACE[i % SPACE.len()]).collect();
    let points: Vec<Point> = divide(r, &weights)
        .into_iter()
        .enumerate()
        .map(|(i, a)| {
            let k = if i % 2 == 0 { CREST[i / 2 % CREST.len()] } else { VALLEY };
            [cx + r[0] * k * a.cos(), cy + r[1] * k * a.sin()]
        })
        .collect();
    // 隣の点との真ん中を通る、なめらかな曲線
    let middle = |i: usize| {
        let (a, b) = (points[i % points.len()], points[(i + 1) % points.len()]);
        [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
    };
    let curves = (0..points.len()).map(|i| Segment::Quad(points[(i + 1) % points.len()], middle(i + 1)));
    std::iter::once(Segment::Move(middle(0))).chain(curves).chain([Segment::Close]).collect()
}

/// フラッシュの線の向き。上から時計回り
fn flash_angles(r: Point) -> Vec<f32> {
    const SPACE: [f32; 7] = [1.0, 1.3, 0.8, 1.15, 0.9, 1.25, 0.75];
    let n = count(r, 1.35, 60, 240);
    divide(r, &(0..n).map(|i| SPACE[i % SPACE.len()]).collect::<Vec<_>>())
}

/// フラッシュの地。縁を細かいギザギザにして、線の間から絵が見えるようにする
fn flash([cx, cy]: Point, r: Point) -> Vec<Segment> {
    const REACH: [f32; 5] = [0.96, 0.9, 0.99, 0.93, 0.95];
    let angles = flash_angles(r);
    let on = |k: f32, a: f32| [cx + r[0] * k * a.cos(), cy + r[1] * k * a.sin()];
    let mut out = Vec::new();
    for (i, &a) in angles.iter().enumerate() {
        let next = angles.get(i + 1).copied().unwrap_or(angles[0] + TAU);
        out.push(if i == 0 { Segment::Move(on(0.88, a)) } else { Segment::Line(on(0.88, a)) });
        out.push(Segment::Line(on(REACH[i % REACH.len()], (a + next) / 2.0)));
    }
    out.push(Segment::Close);
    out
}

/// フラッシュの、両端のとがった線。`width` は一番太い所の太さ（mm）
pub fn rays(form: Form, [cx, cy]: Point, r: Point, width: f32) -> Vec<Vec<Segment>> {
    const START: [f32; 5] = [0.79, 0.73, 0.82, 0.75, 0.77];
    const END: [f32; 7] = [0.98, 0.92, 1.0, 0.95, 0.99, 0.9, 0.97];
    if form.shape != Shape::Flash || width <= 0.0 {
        return vec![];
    }
    let ray = |(i, a): (usize, f32)| {
        let on = |k: f32| [cx + r[0] * k * a.cos(), cy + r[1] * k * a.sin()];
        let (from, to) = (on(START[i % START.len()]), on(END[i % END.len()]));
        let d = [to[0] - from[0], to[1] - from[1]];
        let half = width / 2.0 / d[0].hypot(d[1]).max(0.01);
        // 外側の近くを一番太くする
        let thick = [0, 1].map(|i| from[i] + d[i] * 0.7);
        let side = |s: f32| [thick[0] - d[1] * half * s, thick[1] + d[0] * half * s];
        vec![
            Segment::Move(from),
            Segment::Line(side(-1.0)),
            Segment::Line(to),
            Segment::Line(side(1.0)),
            Segment::Close,
        ]
    };
    flash_angles(r).into_iter().enumerate().map(ray).collect()
}

/// 2つのフキダシをつなぐ、真ん中の細い帯。根元は両方の本体の中に隠す。`by`（mm）だけ細くする。
/// 深く重なっていれば、帯がなくても1つにつながる
pub fn neck(a: Spot, b: Spot, by: f32) -> Option<Vec<Segment>> {
    use Segment::*;
    /// 根元を置く、縁までの割合
    const ROOT: f32 = 0.6;
    let d = [b.center[0] - a.center[0], b.center[1] - a.center[1]];
    let len = d[0].hypot(d[1]);
    let root = |s: Spot, d: Point| edge(s.form, d, s.radius) * ROOT * inner(s.form.shape, [1.0, 1.0])[0];
    let (from, to) = (root(a, d), 1.0 - root(b, d.map(|v| -v)));
    if len < 0.1 || from >= to {
        return None;
    }
    let room = |s: Spot| s.radius[0].min(s.radius[1]) * inner(s.form.shape, [1.0, 1.0])[0];
    let half = (room(a).min(room(b)) * 0.42).clamp(1.0, 7.0) - by;
    if half < 0.3 {
        return None;
    }
    let n = [-d[1] / len, d[0] / len];
    let at = |t: f32, s: f32| [0, 1].map(|i| a.center[i] + d[i] * t + n[i] * s);
    // 根元は太くする。角のある形では、本体から出ない太さにとどめる
    let wide = |s: Spot, t: f32| {
        let hidden = |w: &f32| {
            [-w, *w].iter().all(|w| {
                let p = at(t, *w);
                let from = [p[0] - s.center[0], p[1] - s.center[1]];
                edge(s.form, from, s.radius) * inner(s.form.shape, [1.0, 1.0])[0] >= 1.0
            })
        };
        (0..12).map(|i| half * (1.5 - 0.1 * i as f32)).find(hidden).unwrap_or(half * 0.3)
    };
    let (start, end) = (wide(a, from), wide(b, to));
    // 真ん中は細くする。3次ベジェの真ん中は、端の値の4分の1と、制御点の値の4分の3になる
    let waist = ((half * 0.7 - (start + end) / 8.0) / 0.75).max(half * 0.3);
    let along = |k: f32| from + (to - from) * k;
    // 本体と同じ時計回り
    Some(vec![
        Move(at(from, -start)),
        Cubic(at(along(0.35), -waist), at(along(0.65), -waist), at(to, -end)),
        Line(at(to, end)),
        Cubic(at(along(0.65), waist), at(along(0.35), waist), at(from, start)),
        Close,
    ])
}

/// しっぽの先を決める相手
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Toward {
    /// 相手の範囲 [左, 上, 右, 下]
    pub rect: [f32; 4],
    /// 相手との間（mm）。省略すると相手の大きさから決める
    pub gap: Option<f32>,
}

/// 相手の手前で止まるしっぽの先。顔なら口があるあたりの高さを狙う
pub fn tip_before(form: Form, center: Point, r: Point, toward: Toward, clip: &Polygon) -> Point {
    let Toward { rect, gap } = toward;
    let [left, top, right, bottom] = rect;
    // 大きな顔ほど、近いと目元にかかって見えるので空ける。フキダシが近くて描けないときは詰める
    let wide = ((right - left).min(bottom - top) * 0.12).clamp(1.0, 4.0);
    let first = gap.unwrap_or(wide);
    // それでも描けないほど近いときは、隠しても気にならない浅さまで、相手の縁に重ねる
    let over = -((right - left).min(bottom - top) * EDGE).min(3.0);
    let closer = [1.0, 0.5, 0.0, over / 2.0, over].into_iter().filter(|g| *g < first);
    let tips = std::iter::once(first).chain(closer).filter_map(|gap| stop_before(center, rect, gap, clip));
    let drawn: Vec<_> = tips.filter(|tip| tail(form, center, r, *tip).is_some()).collect();
    // 出っ張りにしか見えないほど短いときは、もう少し近づける。間を決めてあれば、そのとおりにする
    let length = |[x, y]: Point| {
        let d = [x - center[0], y - center[1]];
        d[0].hypot(d[1]) * (1.0 - edge(form, d, r))
    };
    let enough = if form.shape == Shape::Cloud { CLEAR_BUBBLES } else { CLEAR };
    let clear = drawn.iter().find(|tip| gap.is_some() || length(**tip) >= enough).or(drawn.last());
    clear.copied().or_else(|| stop_before(center, rect, 1.0, clip)).unwrap_or(aim(rect))
}

/// しっぽが向かう点
fn aim([l, t, r, b]: [f32; 4]) -> Point {
    [(l + r) / 2.0, t + (b - t) * 0.7]
}

/// 四角の `gap`（mm）手前の点。中心がそれより近ければ、手前がないので `None`
fn stop_before([cx, cy]: Point, rect: [f32; 4], gap: f32, clip: &Polygon) -> Option<Point> {
    let ([l, t, r, b], aim) = (rect, aim(rect));
    let d = [aim[0] - cx, aim[1] - cy];
    // 中心から狙いまでのうち、四角に入る所の割合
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
        return None;
    }
    // コマの外からしっぽを伸ばすときは、コマに入った所まで進める
    let at = |i: u16| {
        let k = k + (1.0 - k) * f32::from(i) / 20.0;
        [cx + d[0] * k, cy + d[1] * k]
    };
    Some((0..=20).map(at).find(|p| clip.contains(*p)).unwrap_or(at(0)))
}

/// 中心から `d` までのうち、フキダシの縁にあたる割合
fn edge(form: Form, d: Point, r: Point) -> f32 {
    match form.shape {
        Shape::Box | Shape::None => box_edge(d, r, form.corner),
        _ => 1.0 / (d[0] / r[0]).hypot(d[1] / r[1]),
    }
}

/// しっぽ。先がフキダシの中にあるときは描けないので`None`
pub fn tail(form: Form, [cx, cy]: Point, r: Point, tip: Point) -> Option<Vec<Vec<Segment>>> {
    use Segment::*;
    let shape = form.shape;
    let [rx, ry] = r;
    let d = [tip[0] - cx, tip[1] - cy];
    if shape == Shape::None {
        return None;
    }
    let edge = edge(form, d, r);
    let len = d[0].hypot(d[1]);
    // 泡は、ある程度の長さがないと点にしか見えない
    let shortest = if shape == Shape::Cloud { len * 0.05 } else { SHORTEST.min(len * 0.05) };
    if !edge.is_finite() || len * (1.0 - edge) <= shortest {
        return None;
    }
    if shape == Shape::Cloud {
        // 考えごとは、話す人に向かって小さくなる泡にする。縁から先まで、少しずつ間を空けて並べる
        const SIZES: [f32; 3] = [1.0, 0.68, 0.45];
        /// これより小さい泡は、髪や背景にまぎれる（mm）
        const SMALLEST: f32 = 1.2;
        /// 線の外に、はっきり見える間と、詰めたときの間（mm）
        const SPACE: [f32; 2] = [1.4, 0.4];
        let gap = len * (1.0 - edge);
        let fit = |n: usize, space: f32| (gap - space * n as f32) / (SIZES[..n].iter().sum::<f32>() * 2.0);
        // 短いときは、数を減らして1つずつを大きくする。それでも小さければ、間を詰める
        let n = [3, 2].into_iter().find(|n| fit(*n, SPACE[0]) >= SMALLEST);
        let (n, room) = match n {
            Some(n) => (n, fit(n, SPACE[0])),
            None if gap >= 2.5 => (2, fit(2, SPACE[1])),
            None => (1, gap * 0.45),
        };
        let largest = (rx.min(ry) * 0.2).clamp(SMALLEST, 3.5).min(room);
        // 余った長さは、間に等しく分ける
        let space = (gap - SIZES[..n].iter().sum::<f32>() * 2.0 * largest) / n as f32;
        let mut at = len * edge;
        let bubbles = SIZES[..n].iter().map(|k| {
            let r = largest * k;
            let t = (at + space + r) / len;
            at += space + r * 2.0;
            // 並ぶ向きには、はみ出さない
            ellipse([cx + d[0] * t, cy + d[1] * t], [r * 1.12, r])
        });
        return Some(bubbles.collect());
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
        // 本体と同じ時計回りにする。1つの図形として塗っても、重なった所が抜けない
        Move([base[0] - n[0], base[1] - n[1]]),
        Quad(mid(-1.0), tip),
        Quad(mid(1.0), [base[0] + n[0], base[1] + n[1]]),
        Close,
    ]])
}

/// 中心から `d` までのうち、角の丸い四角の縁にあたる割合
fn box_edge(d: Point, r: Point, corner: f32) -> f32 {
    let sharp = 1.0 / (d[0].abs() / r[0]).max(d[1].abs() / r[1]);
    if corner <= 0.0 || !sharp.is_finite() {
        return sharp;
    }
    let (mut low, mut high) = (0.0, sharp);
    for _ in 0..24 {
        let k = (low + high) / 2.0;
        if box_reach(d.map(|v| v * k), r, corner) <= 1.0 { low = k } else { high = k }
    }
    low
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::flatten;
    use crate::text::tests::{fonts, setting};
    use crate::text::{Setting, Wrap, typeset};

    const ROUND: [Shape; 5] = [Shape::Ellipse, Shape::Burst, Shape::Cloud, Shape::Wavy, Shape::Flash];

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
            let b = typeset(&setting, text);
            for shape in ROUND.into_iter().chain([Shape::Box]) {
                let r = auto_radius(shape.into(), &b, 5.0);
                assert!(contains(shape.into(), r, &b), "{text} {shape:?}");
                // 余白（文字の6割）を超えて縮めると、はみ出しと判定される
                let cut = 3.1 / inner(shape, [1.0, 1.0])[0];
                assert!(!contains(shape.into(), [r[0] - cut, r[1] - cut], &b), "{text} {shape:?}");
                // 実際に描く形の中に、文字の四隅がある
                let outline = flatten(&body(shape.into(), [0.0, 0.0], r).unwrap());
                assert!(corners(&b).all(|p| outline.contains(p)), "{text} {shape:?}");
            }
        }
    }

    #[test]
    fn shapes_stay_within_their_size() {
        for shape in ROUND {
            for r in [[10.0, 10.0], [12.0, 30.0], [40.0, 15.0]] {
                let [l, t, right, b] = flatten(&body(shape.into(), [50.0, 50.0], r).unwrap()).bounds();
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
        let tip = |from, clip| {
            tip_before(Shape::Ellipse.into(), from, [8.0, 8.0], Toward { rect: face, gap: None }, &square(clip))
        };
        for from in [[60.0, 0.0], [-60.0, 20.0], [0.0, 70.0], [50.0, -50.0]] {
            let [x, y] = tip(from, 100.0);
            let out = (x.abs() - 10.0).max(y.abs() - 10.0);
            assert!((2.3..2.5).contains(&out), "{from:?} {x} {y}");
        }
        // 真横からは口の高さに寄る
        assert!(tip([60.0, 4.0], 100.0)[1] > 3.9);
        // 近いときは、詰めてでも描く
        assert!((tip([21.6, 0.0], 100.0)[0] - 11.0).abs() < 0.1);
        // 顔がコマの端に接していても、先はコマの中に入る
        assert!(square(10.0).contains(tip([60.0, 0.0], 10.0)));
    }

    #[test]
    fn a_tail_gets_short_instead_of_vanishing() {
        let wide = Polygon(vec![[-99.0, -99.0], [99.0, -99.0], [99.0, 99.0], [-99.0, 99.0]]);
        let face = [-10.0, -10.0, 10.0, 10.0];
        let form = Form::from(Shape::Ellipse);
        let tip = |x: f32, gap| tip_before(form, [x, 4.0], [8.0, 8.0], Toward { rect: face, gap }, &wide)[0];
        let drawn = |x: f32| tail(form, [x, 4.0], [8.0, 8.0], [tip(x, None), 4.0]).is_some();
        // 縁が顔から離れていく順。触れるくらい近くても描け、顔の縁から1割までしか入らない
        for x in [18.0, 18.2, 18.6, 19.0, 20.0, 30.0] {
            assert!(drawn(x) && tip(x, None) >= 7.99, "{x} {}", tip(x, None));
        }
        assert!(!drawn(16.0), "顔に大きく重なるときは描かない");
        // 間は選べる。描けないほど広いときは詰める
        assert!((tip(40.0, Some(6.0)) - 16.0).abs() < 0.1 && (tip(40.0, Some(0.0)) - 10.0).abs() < 0.1);
        assert!((tip(20.0, Some(6.0)) - 11.0).abs() < 0.1);
        // 短くても、間を決めてあればそのままにする。決めていなければ、しっぽに見える長さまで近づける
        assert!((tip(20.0, Some(1.0)) - 11.0).abs() < 0.1 && tip(20.0, None) < 9.5);
    }

    #[test]
    fn rounded_boxes_hold_the_text_and_the_tail() {
        let fonts = fonts();
        for text in ["あ", "放課後の\nクリーム\nソーダと\n入道雲", "ながいながいだいめい"] {
            for (horizontal, corner) in [(true, 3.0), (true, 50.0), (false, 50.0)] {
                let b = typeset(&Setting { wrap: Wrap::Never, horizontal, ..setting(&fonts) }, text);
                let form = Form { corner, ..Shape::Box.into() };
                let r = auto_radius(form, &b, 5.0);
                let outline = flatten(&body(form, [0.0, 0.0], r).unwrap());
                assert!(corners(&b).all(|p| outline.contains(p)), "{text} {corner}");
                // しっぽの根元は、どの向きでも本体の中にある
                for i in 0..16 {
                    let a = i as f32 / 16.0 * TAU;
                    let tail = tail(form, [0.0, 0.0], r, [90.0 * a.cos(), 90.0 * a.sin()]).unwrap();
                    let [Segment::Move(a), _, Segment::Quad(_, b), _] = tail[0][..] else { panic!() };
                    let root = [0, 1].map(|i| (a[i] + b[i]) / 2.0);
                    assert!(outline.contains(root), "{text} {corner} {i}");
                }
            }
        }
    }

    #[test]
    fn padding_is_kept_as_written() {
        let fonts = fonts();
        let across = Setting { wrap: Wrap::Never, horizontal: true, ..setting(&fonts) };
        for text in ["おわり", "放課後のクリームソーダ"] {
            let b = typeset(&across, text);
            for (padding, corner) in [([9.0, 2.5], 50.0), ([2.0, 2.0], 0.0), ([0.0, 0.0], 0.0)] {
                let form = Form { corner, padding: Some(padding), ..Shape::Box.into() };
                let r = auto_radius(form, &b, 5.0);
                assert!((r[0] - b.width / 2.0 - padding[0]).abs() < 0.11, "{text} {padding:?} {r:?}");
                assert!((r[1] - b.height / 2.0 - padding[1]).abs() < 0.11, "{text} {padding:?} {r:?}");
                assert!(contains(form, r, &b));
            }
            // 丸い角に文字がかかるときは、広げる
            let form = Form { corner: 50.0, padding: Some([0.0, 0.0]), ..Shape::Box.into() };
            assert!(contains(form, auto_radius(form, &b, 5.0), &b));
        }
    }

    #[test]
    fn a_second_line_stays_between_the_edge_and_the_text() {
        let fonts = fonts();
        let b = typeset(&setting(&fonts), "ずっと\n忘れない");
        for shape in ROUND.into_iter().chain([Shape::Box]).filter(|s| *s != Shape::Flash) {
            for corner in [0.0, 4.0] {
                let form = Form { corner, inset: 1.5, ..shape.into() };
                let r = auto_radius(form, &b, 5.0);
                assert!(contains(form, r, &b) && r[0] > auto_radius(shape.into(), &b, 5.0)[0], "{shape:?}");
                let line = flatten(&inner_body(form, [0.0, 0.0], r, 1.5).unwrap());
                let edge = flatten(&body(form, [0.0, 0.0], r).unwrap());
                assert!(corners(&b).all(|p| line.contains(p)), "{shape:?} {corner}");
                assert!(line.0.iter().all(|p| edge.contains(*p)), "{shape:?} {corner}");
            }
        }
    }

    #[test]
    fn a_neck_joins_two_bodies() {
        for shape in [Shape::Ellipse, Shape::Box, Shape::Cloud, Shape::Wavy, Shape::Burst] {
            for to in [[0.0, 34.0], [28.0, 5.0], [-30.0, 30.0], [60.0, -80.0]] {
                let spot = |center| Spot { form: shape.into(), center, radius: [12.0, 15.0] };
                let (a, b) = (spot([0.0, 0.0]), spot(to));
                let bodies = [a, b].map(|s| flatten(&body(s.form, s.center, s.radius).unwrap()));
                let path = neck(a, b, 0.0).unwrap();
                let joint = flatten(&path);
                // 両端は本体の中に隠れ、2つの中心の間が、とぎれずに埋まる
                let ends = [&path[0], &path[1], &path[2], &path[3]].map(|s| match *s {
                    Segment::Move(p) | Segment::Line(p) | Segment::Cubic(_, _, p) => p,
                    _ => unreachable!(),
                });
                for (p, body) in ends.iter().zip([0, 1, 1, 0]) {
                    assert!(bodies[body].contains(*p), "{shape:?} {to:?} {p:?}");
                }
                for i in 0..=50 {
                    let p = to.map(|v| v * i as f32 / 50.0);
                    assert!(joint.contains(p) || bodies.iter().any(|b| b.contains(p)), "{shape:?} {to:?} {p:?}");
                }
            }
        }
    }

    #[test]
    fn thought_bubbles_are_large_enough_to_see() {
        for (gap, count) in [(3.0, 2), (5.0, 2), (7.0, 2), (12.0, 3), (40.0, 3)] {
            let tip = 10.0 + gap;
            let parts = tail(Shape::Cloud.into(), [0.0, 0.0], [10.0, 14.0], [tip, 0.0]).unwrap();
            let spans: Vec<_> = parts.iter().map(|p| flatten(p).bounds()).map(|[l, _, r, _]| [l, r]).collect();
            assert_eq!(spans.len(), count, "{gap}");
            assert!(spans.iter().all(|[l, r]| r - l >= 0.95), "{gap} {spans:?}");
            assert!(spans[0][0] >= 9.6 && spans[count - 1][1] <= tip + 0.3, "{gap} {spans:?}");
            assert!(spans.windows(2).all(|w| w[0][1] <= w[1][0] + 0.2), "{gap} {spans:?}");
        }
    }

    #[test]
    fn tail_needs_a_tip_outside() {
        for shape in ROUND {
            assert!(tail(shape.into(), [0.0, 0.0], [10.0, 10.0], [3.0, 3.0]).is_none());
            assert!(tail(shape.into(), [0.0, 0.0], [10.0, 10.0], [0.0, 0.0]).is_none());
            assert!(tail(shape.into(), [0.0, 0.0], [10.0, 10.0], [0.0, 20.0]).is_some());
        }
    }
}
