//! 自動検査。配置を調べ、場所と直し方を返す。

use serde_json::{Value, json};

use crate::compose::{Arrangement, PlacedBalloon, PlacedPanel, Q};
use crate::diagnostic::{Diagnostic, Rule};
use crate::edit::{Edit, round};
use crate::layout::{Point, Polygon};
use crate::manuscript::{Balloon, Direction, Panel, Shape};
use crate::scene::flatten;
use crate::{Page, Project, balloon, lock};

/// 裁断のずれを見込み、文字を置かない幅（mm）
const SAFE: f32 = 3.0;
/// 印刷で粗く見え始める目安
const MIN_DPI: f32 = 200.0;
/// 読みにくくなる大きさ（級）
const MIN_SIZE: f32 = 12.0;
/// `focus` とコマの中心のずれを、見えている範囲に対してどこまで黙って許すか
const FOCUS_SLACK: f32 = 0.1;
/// 切れたとみなさない誤差（mm）
const TOLERANCE: f32 = 0.1;
/// 見せたい範囲を隠してもよい割合
const COVER: f32 = 0.1;

type Rect = [f32; 4];

/// ページ上に置いた `keepout`
struct Keepout<'a> {
    panel: &'a str,
    label: &'a str,
    rect: Rect,
}

pub fn run(project: &Project, page: &Page, a: &Arrangement) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let mut keepouts = Vec::new();
    for (placed, panel) in a.panels.iter().filter_map(|p| Some((p, page.panels.iter().find(|q| q.id == p.id)?))) {
        image(a, placed, panel, &mut keepouts, &mut out);
    }
    for (i, (placed, source)) in a.balloons.iter().zip(&page.balloons).enumerate() {
        text(a, placed, source, &mut out);
        tail(a, placed, &mut out);
        covers(a, i, &keepouts, &mut out);
    }
    order(a, project.book.page.direction, &mut out);
    out.extend(lock::check(&project.root, &a.fonts));
    out
}

fn set(target: &str, key: &str, value: Value) -> Edit {
    Edit::Set { target: target.into(), values: [(key.to_string(), value)].into_iter().collect() }
}

fn pair(p: Point) -> Value {
    json!([round(p[0], 2), round(p[1], 2)])
}

/// ページ上の位置を、`at` と `tail_to` の値に変える
fn ratio(panel: &PlacedPanel, p: Point) -> Point {
    let [l, t, r, b] = panel.shape.frame.bounds();
    [(p[0] - l) / (r - l), (p[1] - t) / (b - t)]
}

fn image<'a>(
    a: &Arrangement,
    placed: &'a PlacedPanel,
    panel: &'a Panel,
    keepouts: &mut Vec<Keepout<'a>>,
    out: &mut Vec<Diagnostic>,
) {
    let Some((_, fit)) = &placed.image else { return };
    let (id, clip) = (&panel.id, &placed.shape.clip);

    let shown = fit.center();
    let far = |i: usize| (panel.focus[i] - shown[i]).abs() * fit.image[i] > fit.view[i] * FOCUS_SLACK;
    if far(0) || far(1) {
        let v = fit.visible(clip, a.size);
        out.push(
            Diagnostic::new(
                Rule::FocusStopped,
                id,
                format!(
                    "画像の端に達したため、focus = [{:.2}, {:.2}] をコマの中心に置けません。\
                     見えているのは画像の横{:.2}〜{:.2}、縦{:.2}〜{:.2}です",
                    panel.focus[0], panel.focus[1], v[0], v[2], v[1], v[3]
                ),
                format!(
                    "動かすには zoom を上げてください。このままでよければ focus = [{:.2}, {:.2}] と書いてください",
                    shown[0], shown[1]
                ),
            )
            .fix(set(id, "focus", pair(shown))),
        );
    }

    for k in &panel.keepout {
        let rect = fit.rect_to_page(k.rect);
        // 誤差のぶんだけ小さくして調べる
        let [l, t, r, b] = [rect[0] + TOLERANCE, rect[1] + TOLERANCE, rect[2] - TOLERANCE, rect[3] - TOLERANCE];
        let on_page = l >= 0.0 && t >= 0.0 && r <= a.size[0] && b <= a.size[1];
        if !(on_page && [[l, t], [r, t], [r, b], [l, b]].iter().all(|p| clip.contains(*p))) {
            out.push(Diagnostic::new(
                Rule::KeepoutCut,
                id,
                format!("keepout「{}」がコマかページの端で切れています", k.label),
                "focus を寄せる、zoom を下げる、コマを広げる、bleed を外す、のどれかで直してください",
            ));
        }
        keepouts.push(Keepout { panel: id, label: &k.label, rect });
    }

    let dpi = fit.dpi();
    // 表示は1dpi単位なので、丸めて目安に届くものは注意しない
    if dpi.round() < MIN_DPI {
        let [w, h] = fit.image.map(|v| (v * MIN_DPI / dpi - 0.01).ceil());
        // 切り捨てて、書いたとおりにすれば必ず足りるようにする
        let enough = (panel.zoom * dpi / MIN_DPI * 100.0 + 0.01).floor() / 100.0;
        let (smaller, fix) = if enough >= 1.0 {
            (format!("zoom を{enough:.2}以下に下げるか"), Some(set(id, "zoom", json!(round(enough, 2)))))
        } else {
            (format!("コマを今の{:.0}%以下に小さくするか", (dpi / MIN_DPI * 100.0 + 0.01).floor()), None)
        };
        out.push(
            Diagnostic::new(
                Rule::LowResolution,
                id,
                format!("画像の解像度が低めです（仕上がりで約{dpi:.0}dpi、目安は{MIN_DPI:.0}dpi以上）"),
                format!("{smaller}、{w:.0}×{h:.0}px以上の画像に替えてください"),
            )
            .fix(fix),
        );
    }
}

fn text(a: &Arrangement, b: &PlacedBalloon, source: &Balloon, out: &mut Vec<Diagnostic>) {
    let target = b.target();
    let full = balloon::fullness(b.shape, b.radius, &b.text);
    if full > 1.0 {
        let need = balloon::auto_radius(b.shape, &b.text, b.font_size).map(|r| (r * 20.0).ceil() / 10.0);
        let scale = (source.font_scale / full * 100.0).floor() / 100.0;
        out.push(
            Diagnostic::new(
                Rule::TextOverflow,
                &target,
                format!(
                    "文字がフキダシからはみ出しています（今の大きさは{:.1}×{:.1}mm、余白を含めて必要なのは{:.1}×{:.1}mm）",
                    b.radius[0] * 2.0,
                    b.radius[1] * 2.0,
                    need[0],
                    need[1]
                ),
                "size を広げるか省く、font_scale を下げる、改行を変える、のどれかで直してください",
            )
            .fix(set(&b.id, "size", json!([round(need[0], 1), round(need[1], 1)])))
            .fix((scale > 0.0).then(|| set(&b.id, "font_scale", json!(round(scale, 2))))),
        );
    }

    for (i, font) in a.fonts.list.iter().enumerate() {
        let chars: String = b.text.missing.iter().filter(|m| m.1 == i).map(|m| m.0).collect();
        if !chars.is_empty() {
            out.push(Diagnostic::new(
                Rule::MissingGlyph,
                &target,
                format!("書体「{}」にない文字があります: {chars}", font.name),
                "別の文字に言い換えるか、その文字を持つ書体のスタイルを使ってください",
            ));
        }
    }

    let [l, t, r, bottom] = b.text_rect();
    let [w, h] = a.size;
    let over = [l - SAFE, t - SAFE, w - SAFE - r, h - SAFE - bottom].into_iter().fold(f32::MAX, f32::min);
    if over < 0.0 {
        let fits = r - l <= w - SAFE * 2.0 && bottom - t <= h - SAFE * 2.0;
        let moved = [
            b.center[0].clamp(SAFE + (r - l) / 2.0, (w - SAFE - (r - l) / 2.0).max(SAFE + (r - l) / 2.0)),
            b.center[1]
                .clamp(SAFE + (bottom - t) / 2.0, (h - SAFE - (bottom - t) / 2.0).max(SAFE + (bottom - t) / 2.0)),
        ];
        // 丸めても内側に残るよう、少し余分に寄せる
        let inward = [0, 1]
            .map(|i| moved[i] + (moved[i] - b.center[i]).signum() * if moved[i] == b.center[i] { 0.0 } else { 1.0 });
        out.push(
            Diagnostic::new(
                Rule::OutOfPage,
                &target,
                format!("文字がページの端から{SAFE}mm以内にあり、裁断で切れるおそれがあります（{:.1}mm不足）", -over),
                if fits {
                    "at を内側に動かしてください"
                } else {
                    "文字がページに収まりません。改行するか font_scale を下げてください"
                },
            )
            .fix(a.panel(&b.panel).filter(|_| fits).map(|p| set(&b.id, "at", pair(ratio(p, inward))))),
        );
    }

    let q = b.font_size / Q;
    if q < MIN_SIZE - 0.01 {
        let scale = (source.font_scale * MIN_SIZE / q * 100.0).ceil() / 100.0;
        out.push(
            Diagnostic::new(
                Rule::TextTooSmall,
                &target,
                format!("文字が小さすぎます（{q:.1}級、目安は{MIN_SIZE:.0}級以上）"),
                "font_scale かスタイルの size を上げてください",
            )
            .fix(set(&b.id, "font_scale", json!(round(scale, 2)))),
        );
    }
}

fn tail(a: &Arrangement, b: &PlacedBalloon, out: &mut Vec<Diagnostic>) {
    let Some(tip) = b.tip else { return };
    let remove = set(&b.id, "tail_to", Value::Null);
    let target = b.target();
    if b.shape == Shape::None {
        out.push(
            Diagnostic::new(
                Rule::TailTarget,
                target,
                "文字だけの形（shape = \"none\"）には、しっぽを描けません",
                "tail_to を消すか、shape を変えてください",
            )
            .fix(remove),
        );
        return;
    }
    if balloon::tail(b.shape, b.center, b.radius, tip).is_none() {
        out.push(
            Diagnostic::new(
                Rule::TailTarget,
                target,
                "しっぽの先がフキダシの中にあるため、しっぽを描けません",
                "tail_to を話す人の口の近くに動かすか、消してください",
            )
            .fix(remove),
        );
        return;
    }
    let Some(panel) = a.panel(&b.panel) else { return };
    let on_page = (0.0..=a.size[0]).contains(&tip[0]) && (0.0..=a.size[1]).contains(&tip[1]);
    if on_page && panel.shape.clip.contains(tip) {
        return;
    }
    // フキダシの中心へ向けて戻し、コマに入った所を候補にする
    let clip = &panel.shape.clip;
    let inside = (1..100).map(|i| i as f32 / 100.0).find_map(|k| {
        let p = [0, 1].map(|i| tip[i] + (b.center[i] - tip[i]) * k);
        // 候補として書く桁数に丸めても、コマの中に残る点を選ぶ
        let p = panel.shape.frame.at(ratio(panel, p).map(|v| round(v, 2) as f32));
        let ok = clip.contains(p) && (0.0..=a.size[0]).contains(&p[0]) && (0.0..=a.size[1]).contains(&p[1]);
        (ok && balloon::tail(b.shape, b.center, b.radius, p).is_some()).then_some(p)
    });
    out.push(
        Diagnostic::new(
            Rule::TailTarget,
            target,
            format!("しっぽの先がコマ「{}」の外に出ています", b.panel),
            "tail_to を話す人の口の近くに動かしてください",
        )
        .fix(inside.map(|p| set(&b.id, "tail_to", pair(ratio(panel, p))))),
    );
}

/// フキダシが隠す範囲。中心からの位置で表す
fn cover_shape(b: &PlacedBalloon) -> Vec<Polygon> {
    let rect = |&[l, t, r, b]: &Rect| Polygon(vec![[l, t], [r, t], [r, b], [l, b]]);
    match balloon::body(b.shape, [0.0, 0.0], b.radius) {
        Some(body) => vec![flatten(&body)],
        None => b.text.lines.iter().map(rect).collect(),
    }
}

/// `rect` のうち、`center` に置いた形が隠す割合
fn covered(shape: &[Polygon], center: Point, [l, t, r, b]: Rect) -> f32 {
    const N: usize = 12;
    let step = |from: f32, to: f32, i: usize| from + (to - from) * (i as f32 + 0.5) / N as f32;
    let hits = (0..N * N)
        .filter(|i| {
            let p = [step(l, r, i % N) - center[0], step(t, b, i / N) - center[1]];
            shape.iter().any(|s| s.contains(p))
        })
        .count();
    hits as f32 / (N * N) as f32
}

fn covers(a: &Arrangement, index: usize, keepouts: &[Keepout], out: &mut Vec<Diagnostic>) {
    let b = &a.balloons[index];
    let shape = cover_shape(b);
    let hidden: Vec<_> =
        keepouts.iter().map(|k| (k, covered(&shape, b.center, k.rect))).filter(|(_, c)| *c > COVER).collect();
    if hidden.is_empty() {
        return;
    }
    let panel = a.panel(&b.panel);
    let free = panel.and_then(|p| free_place(a, index, p, &shape, keepouts)).zip(panel);
    let mut fix = free.map(|(place, panel)| set(&b.id, "at", pair(ratio(panel, place))));
    for (k, c) in hidden {
        out.push(
            Diagnostic::new(
                Rule::CoversKeepout,
                b.target(),
                format!("コマ「{}」の keepout「{}」を{:.0}%隠しています", k.panel, k.label, c * 100.0),
                "at を動かすか、font_scale や size で小さくしてください",
            )
            .fix(fix.take()),
        );
    }
}

/// 見せたい範囲にも他のフキダシにも重ならない、一番近い置き場所
fn free_place(
    a: &Arrangement,
    index: usize,
    panel: &PlacedPanel,
    shape: &[Polygon],
    keepouts: &[Keepout],
) -> Option<Point> {
    let b = &a.balloons[index];
    let frame = panel.shape.frame.bounds();
    let [rx, ry] = b.radius;
    let (tw, th) = (b.text.width / 2.0 + SAFE, b.text.height / 2.0 + SAFE);
    let clear = |p: Point| {
        let on_page = p[0] >= tw && p[1] >= th && p[0] <= a.size[0] - tw && p[1] <= a.size[1] - th;
        let in_panel = p[0] >= frame[0] && p[0] <= frame[2] && p[1] >= frame[1] && p[1] <= frame[3];
        let apart = |o: &PlacedBalloon| {
            // 丸い形どうしは四隅が空くので、少し重なるのを許す
            (o.center[0] - p[0]).abs() > (o.radius[0] + rx) * 0.9
                || (o.center[1] - p[1]).abs() > (o.radius[1] + ry) * 0.9
        };
        on_page
            && in_panel
            && a.balloons.iter().enumerate().all(|(i, o)| i == index || apart(o))
            && keepouts.iter().all(|k| covered(shape, p, k.rect) < COVER / 2.0)
            && b.tip.is_none_or(|tip| balloon::tail(b.shape, p, b.radius, tip).is_some())
    };
    (1..=60).find_map(|ring| {
        (0..24).find_map(|i| {
            let angle = i as f32 / 24.0 * std::f32::consts::TAU;
            let d = ring as f32 * 2.0;
            let p = [b.center[0] + d * angle.cos(), b.center[1] + d * angle.sin()];
            clear(p).then_some(p)
        })
    })
}

/// 同じコマのフキダシが、書いた順に読まれる位置にあるか
fn order(a: &Arrangement, direction: Direction, out: &mut Vec<Diagnostic>) {
    // 文字だけのものは描き文字のことが多く、読む順に縛られない
    let read: Vec<_> = a.balloons.iter().filter(|b| b.shape != Shape::None).collect();
    for (i, later) in read.iter().enumerate() {
        let before = read[..i].iter().find(|earlier| {
            if earlier.panel != later.panel {
                return false;
            }
            // 大きさに対する、読み進む向きと下向きのずれ
            let gap = |k: usize| (later.center[k] - earlier.center[k]) / (later.radius[k] + earlier.radius[k]);
            let ahead = if direction == Direction::Rtl { -gap(0) } else { gap(0) };
            let down = gap(1);
            (ahead <= -0.5 && down < 0.5) || (down <= -0.5 && ahead < 0.5)
        });
        if let Some(earlier) = before {
            out.push(
                Diagnostic::new(
                    Rule::ReadingOrder,
                    later.target(),
                    format!("原稿では「{}」のあとなのに、先に読まれる位置にあります", earlier.id),
                    format!(
                        "先に読ませたいなら原稿の順を入れ替え、そうでなければ「{}」より{}か下に動かしてください",
                        earlier.id,
                        if direction == Direction::Rtl { "左" } else { "右" }
                    ),
                )
                .fix(Edit::Move {
                    target: later.id.clone(),
                    before: Some(earlier.id.clone()),
                    after: None,
                }),
            );
        }
    }
}
