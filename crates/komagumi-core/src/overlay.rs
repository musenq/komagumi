//! IDと `keepout`、`at` の目盛りを重ねた、確認用の表示。AIが「b3を左へ」のように、画像を見て場所を指せるようにする。

use skrifa::instance::{LocationRef, Size};
use skrifa::{FontRef, MetadataProvider};

use crate::Result;
use crate::compose::{Arrangement, Guides};
use crate::font::Font;
use crate::layout::{Point, Polygon};
use crate::manuscript::Shape;
use crate::press::safe_area;
use crate::scene::{Color, Glyph, Item, Part, Segment};

/// 文字の大きさ（mm）
const SIZE: f32 = 4.0;
/// 文字と枠の間
const PAD: f32 = 0.8;
/// 枠の線
const LINE: f32 = 0.3;
/// 札を隣に置くときの、札の中心までの距離
const BESIDE: f32 = 2.9;
/// `keepout` の枠の太さ。どんな絵の上でも見えるよう、黒いフチのある白い線にする
const BAND: f32 = 0.5;
/// 目盛りの線の太さと色。どんな絵の上でも見えるよう、細い白を下に敷く
const TICK: f32 = 0.14;
const TICK_COLOR: Color = Color([0, 130, 200]);
/// 目盛りの数字の大きさ（mm）。コマの間の狭い所に収める
const TICK_SIZE: f32 = 2.2;
/// 安全な範囲の線の太さと色
const SAFE: f32 = 0.4;
const SAFE_COLOR: Color = Color([214, 40, 90]);
/// 札の白さ。下の絵と文字が少し見えるようにする
const CLEAR: f32 = 0.72;

/// 配置に重ねる図形と文字
#[derive(Default)]
pub struct Marks {
    /// コマの上、フキダシの下に描くもの。セリフを読めるままにする
    pub under: Vec<Item>,
    /// 一番上に描くもの
    pub over: Vec<Item>,
}

/// 確認用の表示を作る。描くための書体は `a.fonts` に足す
pub fn marks(a: &mut Arrangement, guides: Guides) -> Result<Marks> {
    if guides == Guides::default() {
        return Ok(Marks::default());
    }
    // 内蔵の書体なので、作品フォルダは使わない
    let index = a.fonts.load("gothic", std::path::Path::new(""))?;
    let font = &a.fonts.list[index];
    let (mut under, mut out) = (Vec::new(), Vec::new());
    if guides.safe {
        let [l, t, r, b] = safe_area(a);
        let band = |w: f32| {
            let edges = [[l - w, t - w, r + w, t], [l - w, b, r + w, b + w], [l - w, t, l, b], [r, t, r + w, b]];
            edges.map(rectangle).to_vec()
        };
        // 内側の縁が、安全な範囲の端になる
        out.push(Item::plain(Part::Guide, band(SAFE + 0.2), Color::WHITE));
        out.push(Item::plain(Part::Guide, band(SAFE), SAFE_COLOR));
    }
    if guides.grid {
        for p in &a.panels {
            grid(&mut under, &p.shape.frame);
        }
        // 数字は、隣のコマの線に隠れないよう、線を全部引いてから書く
        for p in &a.panels {
            numbers(&mut under, font, index, &p.shape.frame, a.size);
        }
    }
    if !guides.ids {
        return Ok(Marks { under, over: out });
    }
    for p in &a.panels {
        for (label, rect) in &p.keepout {
            out.push(Item::Shapes {
                part: Part::Guide,
                paths: frame(*rect),
                stroke: Some((LINE, Color::BLACK)),
                fill: Some(Color::WHITE),
                opacity: 1.0,
                shadow: None,
                clip: None,
            });
            // 枠のすぐ下に付け、中の絵を隠さない
            tag(&mut out, font, index, label, SIZE, [(rect[0] + rect[2]) / 2.0, rect[3] + BESIDE], a.size);
        }
    }
    for p in &a.panels {
        let place = corners(&p.shape.clip, a.size);
        // 左上から順に、フキダシにかからない角を選ぶ
        let clear = |c: &Point| {
            a.balloons.iter().all(|b| {
                let [l, t, r, bottom] = b.rect();
                c[0] + 5.0 < l || c[0] - 5.0 > r || c[1] + 4.0 < t || c[1] - 4.0 > bottom + SIZE
            })
        };
        if let Some(center) = place.iter().copied().find(clear).or(place.first().copied()) {
            tag(&mut out, font, index, &p.id, SIZE, center, a.size);
        }
    }
    for b in &a.balloons {
        let half = b.radius[1].max(b.text.height / 2.0);
        // 上の端まで文字のある形では、文字にかからないように上へ離す
        let gap = if matches!(b.shape(), Shape::None | Shape::Box) { BESIDE } else { 0.0 };
        tag(&mut out, font, index, &b.id, SIZE, [b.center[0], b.center[1] - half - gap], a.size);
    }
    Ok(Marks { under, over: out })
}

/// コマの4つの角の内側。左上、右上、左下、右下の順
fn corners(clip: &Polygon, page: Point) -> Vec<Point> {
    let nearest = |[sx, sy]: Point| {
        let far = |p: &Point| p[0] * sx + p[1] * sy;
        let corner = clip.0.iter().copied().min_by(|a, b| far(a).total_cmp(&far(b)))?;
        // 断ち切りの角は紙の外にある
        let [x, y] = [0, 1].map(|i| corner[i].clamp(0.0, page[i]));
        Some([x + sx * 6.0, y + sy * 5.0])
    };
    [[1.0, 1.0], [-1.0, 1.0], [1.0, -1.0], [-1.0, -1.0]].into_iter().filter_map(nearest).collect()
}

/// 目盛りの線の位置。向き（0が縦の線）、`at` の10倍、座標、線の始まりと終わり
fn ticks(frame: &Polygon) -> Vec<(usize, usize, f32, [f32; 2])> {
    let bounds = frame.bounds();
    let tick = |(axis, i): (usize, usize)| {
        let at = bounds[axis] + (bounds[axis + 2] - bounds[axis]) * i as f32 / 10.0;
        Some((axis, i, at, crossing(frame, axis, at)?))
    };
    [0, 1].into_iter().flat_map(|axis| (1..10).map(move |i| (axis, i))).filter_map(tick).collect()
}

/// 0.2ごとの数字。中のフキダシと重ならないよう、コマの上と左の外側に置く
fn numbers(out: &mut Vec<Item>, font: &Font, index: usize, frame: &Polygon, page: Point) {
    for (axis, i, at, [from, _]) in ticks(frame).into_iter().filter(|t| t.1 % 2 == 0) {
        let center = if axis == 0 { [at, from - TICK_SIZE * 0.68] } else { [from - TICK_SIZE * 0.68, at] };
        tag(out, font, index, &format!(".{i}"), TICK_SIZE, center, page);
    }
}

/// コマの中に、`at` の0.1ごとの線を引く
fn grid(out: &mut Vec<Item>, frame: &Polygon) {
    let lines = ticks(frame);
    let bands = |grow: f32| {
        let band = |&(axis, i, at, [from, to]): &(usize, usize, f32, [f32; 2])| {
            // 真ん中の線は太くして、数えやすくする
            let half = if i == 5 { TICK * 1.1 } else { TICK / 2.0 };
            let (low, high) = (at - half - grow, at + half + grow);
            rectangle(if axis == 0 { [low, from, high, to] } else { [from, low, to, high] })
        };
        lines.iter().map(band).collect()
    };
    out.push(Item::plain(Part::Guide, bands(0.12), Color::WHITE));
    out.push(Item::plain(Part::Guide, bands(0.0), TICK_COLOR));
}

/// `axis` の座標が `at` の直線のうち、形の中を通る範囲
fn crossing(shape: &Polygon, axis: usize, at: f32) -> Option<[f32; 2]> {
    let points = &shape.0;
    let hits = points.iter().enumerate().filter_map(|(i, a)| {
        let b = points[(i + 1) % points.len()];
        let k = (at - a[axis]) / (b[axis] - a[axis]);
        ((a[axis] > at) != (b[axis] > at)).then(|| a[1 - axis] + (b[1 - axis] - a[1 - axis]) * k)
    });
    let [from, to] = hits.fold([f32::MAX, f32::MIN], |[l, h], v| [l.min(v), h.max(v)]);
    (from < to).then_some([from, to])
}

pub fn rectangle([l, t, r, b]: [f32; 4]) -> Vec<Segment> {
    crate::compose::outline(&[[l, t], [r, t], [r, b], [l, b]])
}

/// 中を塗らない四角。4本の帯で作る
fn frame([l, t, r, b]: [f32; 4]) -> Vec<Vec<Segment>> {
    let w = BAND / 2.0;
    [
        [l - w, t - w, r + w, t + w],
        [l - w, b - w, r + w, b + w],
        [l - w, t - w, l + w, b + w],
        [r - w, t - w, r + w, b + w],
    ]
    .map(rectangle)
    .to_vec()
}

/// 白い札に横書きで名前を書く。`size` は文字の大きさ、`center` は札の中心。ページの外には出さない
pub(crate) fn tag(out: &mut Vec<Item>, font: &Font, index: usize, name: &str, size: f32, center: Point, page: Point) {
    let Ok(face) = FontRef::from_index(&font.data, 0) else { return };
    let (map, metrics) = (face.charmap(), face.glyph_metrics(Size::new(size), LocationRef::default()));
    let letters: Vec<_> = name
        .char_indices()
        .map(|(i, c)| {
            let id = map.map(c).unwrap_or_default();
            (id, metrics.advance_width(id).unwrap_or(size), [i, i + c.len_utf8()])
        })
        .collect();
    let width: f32 = letters.iter().map(|l| l.1).sum();
    // 小さい文字の札は、線も余白も細くする
    let (pad, line) = (PAD * (size / SIZE).min(1.0), LINE * (size / SIZE).min(1.0));
    let half = [width / 2.0 + pad, font.cap_height * size / 2.0 + pad];
    let [x, y] = [0, 1].map(|i| {
        let edge = half[i] + line;
        center[i].min(page[i] - edge).max(edge)
    });
    out.push(Item::Shapes {
        part: Part::Guide,
        paths: vec![rectangle([x - half[0], y - half[1], x + half[0], y + half[1]])],
        stroke: Some((line, Color::BLACK)),
        fill: Some(Color::WHITE),
        opacity: CLEAR,
        shadow: None,
        clip: None,
    });
    let mut at = x - width / 2.0;
    let baseline = y + font.cap_height * size / 2.0;
    let glyphs = letters
        .into_iter()
        .map(|(id, advance, text)| {
            let origin = [at, baseline];
            at += advance;
            Glyph { font: index, id: id.to_u32(), origin, matrix: [size, 0.0, 0.0, -size], text }
        })
        .collect();
    out.push(Item::Glyphs {
        part: Part::Guide,
        glyphs,
        text: name.into(),
        color: Color::BLACK,
        gradient: None,
        outlines: vec![],
        shadow: None,
        clip: None,
    });
}
