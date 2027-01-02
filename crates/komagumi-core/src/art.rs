//! 必要な絵の一覧。コマごとに、描く内容、大きさ、フキダシの重なる所を出す。絵がなくても、絵を置くときと同じ計算を使う。

use std::collections::BTreeMap;
use std::path::Path;

use serde::Serialize;

use crate::compose::{Arrangement, PlacedBalloon, PlacedPanel};
use crate::diagnostic::{Diagnostic, Rule};
use crate::edit::round;
use crate::fit::Fit;
use crate::layout::Polygon;
use crate::manuscript::Panel;
use crate::{Page, Project, Result, arrange};

/// 印刷する絵に求める解像度（dpi）。カラーと、白黒の線画
pub const COLOR_DPI: f32 = 350.0;
pub const MONO_DPI: f32 = 600.0;
/// これより小さければ、切れていないとみなす（画像に対する割合）
const WHOLE: f32 = 0.005;
/// 形の違いで、絵の幅か高さがこれより残らなければ知らせる。完成した作品でも半分近く切ることは珍しくない
const KEPT: f32 = 0.5;
/// すすめる大きさは、必要な大きさのこの倍。絵を入れたあとにコマを少し直しても、足りるようにする
const ROOM: f32 = 1.1;
/// カラー印刷の目安に、この割合まで届いていれば知らせない。見た目では分からない差
const NEARLY: f32 = 0.95;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    /// 絵待ち。描く内容だけがある
    Waiting,
    /// 画像のファイルがないか、読めない
    Missing,
    /// 印刷には粗い。`check --print` と同じ目安
    LowResolution,
    /// そろっている
    Ready,
    /// 描く内容も絵もない。わざと空けたコマかもしれない
    Unwritten,
}

impl State {
    pub const ALL: [Self; 5] = [Self::Waiting, Self::Missing, Self::LowResolution, Self::Ready, Self::Unwritten];

    pub fn label(self) -> &'static str {
        match self {
            Self::Waiting => tr!("絵待ち", "Awaiting art"),
            Self::Missing => tr!("ファイルが見つからないか読めない", "File missing or unreadable"),
            Self::LowResolution => tr!("解像度不足", "Low resolution"),
            Self::Ready => tr!("そろっている", "Ready"),
            Self::Unwritten => tr!("未記入", "Not described"),
        }
    }
}

/// 絵1枚。範囲はどれも、`pixels` の縦横比で描いた画像に対する割合の [左, 上, 幅, 高さ]（`keepout` の `rect` と同じ）
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Art {
    pub page: u32,
    pub panel: String,
    /// 1枚の絵でつながっている、向かいのページのコマ
    #[serde(skip_serializing_if = "Option::is_none")]
    pub joined: Option<Joined>,
    pub state: State,
    /// 描く内容
    pub art: Option<String>,
    /// 原稿に書いてある画像
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<Picture>,
    /// 今の画像について、確かめたほうがよいこと。わざとならそのままでよいので、`state` は変えない
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<Note>,
    /// コマの中のセリフ。読む順
    pub lines: Vec<Line>,
    /// 絵が覆う大きさ [幅, 高さ]（mm）。断ち切りの塗り足しも入る
    pub size_mm: [f64; 2],
    /// 幅÷高さ
    pub aspect: f64,
    pub pixels: Pixels,
    /// フキダシの重なる範囲。顔や手を置かないほうがよい
    pub balloons: Vec<Covered>,
    /// 仕上がりで見える範囲。塗り足しやトリミングで切れる所があるときだけ
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visible: Option<[f64; 4]>,
    /// 四角でないコマの形。画像に対する割合の頂点。この外は切れて見えない
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shape: Vec<[f64; 2]>,
    /// 見開きの谷間の横の位置（画像に対する割合）。顔や手を置かないほうがよい
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fold: Option<f64>,
    /// 飛び出し画像（`cutout`）もあるコマか。その絵は一覧に入らない
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cutout: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Joined {
    pub page: u32,
    pub panel: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Picture {
    pub path: String,
    /// 今の画像の寸法（px）と、仕上がりの解像度。読めなければない
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<[u32; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dpi: Option<f64>,
    /// 今の画像の幅÷高さ
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aspect: Option<f64>,
    /// 今の画像のうち、コマを囲む四角の中に見えている範囲 [左, 上, 幅, 高さ]。`zoom` も入る
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shown: Option<[f64; 4]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum NoteKind {
    /// 縦横比がコマと大きく違い、広い範囲が切れる
    ShapeMismatch,
    /// `check` の下限は満たすが、カラー印刷の目安にはっきり足りない
    #[serde(rename = "below-350dpi")]
    BelowColorDpi,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Note {
    pub kind: NoteKind,
    pub message: String,
    /// 直し方
    pub hint: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Line {
    /// 見開きの、向かいのページにあるとき
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    /// `p1/b1` の形
    pub target: String,
    pub text: String,
}

/// 絵の寸法 [幅, 高さ]（px）。`suggested` は余裕を持たせた大きさで、ほかは最低限
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Pixels {
    pub color_suggested: [u32; 2],
    pub mono_suggested: [u32; 2],
    pub color_350dpi: [u32; 2],
    pub mono_600dpi: [u32; 2],
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Covered {
    /// 見開きの、向かいのページにあるとき
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    pub target: String,
    pub rect: [f64; 4],
}

/// 一覧と、一覧にできなかった所
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Arts {
    pub arts: Vec<Art>,
    /// 読めないページと、つながっていない見開き
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<Problem>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Problem {
    pub page: u32,
    #[serde(flatten)]
    pub diagnostic: Diagnostic,
}

/// 読んで配置を決めたページ。見開きでは、向かいのページも使う
struct Read {
    page: Page,
    placed: Arrangement,
}

/// `pages` の絵の一覧。見開きの絵は、どちらのページを選んでも1枚として出す。`coarse` は、画像が印刷には粗いかを調べる
pub fn arts(project: &Project, pages: &[u32], coarse: impl Fn(&Path, &Fit) -> bool) -> Result<Arts> {
    let mut read = BTreeMap::new();
    let mut out = Arts { arts: vec![], problems: vec![] };
    let mut pages = pages.to_vec();
    pages.sort_unstable();
    pages.dedup();
    let pages = &pages;
    let mut load = |n: u32| {
        read.entry(n).or_insert_with(|| {
            let page = project.page(n)?;
            let placed = arrange(project, &page)?;
            Ok::<_, crate::Error>(Read { page, placed })
        });
    };
    for n in pages {
        load(*n);
    }
    // 見開きの相手は、選ばれていなくても、絵とフキダシの位置に要る
    let others: Vec<u32> = pages.iter().filter_map(|n| crate::spread::facing(&project.book.page, *n)).collect();
    for n in others.into_iter().filter(|n| project.page_path(*n).exists()) {
        load(n);
    }
    for n in pages {
        let here = match &read[n] {
            Ok(here) => here,
            Err(e) => {
                out.problems.push(Problem { page: *n, diagnostic: Diagnostic::unreadable(e) });
                continue;
            }
        };
        let broken = here.placed.diagnostics.iter().filter(|d| d.rule == Rule::SpreadBroken);
        out.problems.extend(broken.map(|d| Problem { page: *n, diagnostic: d.clone() }));
        // つぶれたコマには、絵の大きさがない
        let collapsed = here.placed.diagnostics.iter().filter(|d| d.rule == Rule::PanelCollapsed);
        out.problems.extend(collapsed.map(|d| Problem { page: *n, diagnostic: d.clone() }));
        for panel in &here.page.panels {
            let Some(placed) = here.placed.panel(&panel.id) else { continue };
            match &placed.joint {
                // 続きのコマは、絵の書いてあるコマと一緒に出す
                Some(joint) if joint.continues => {
                    let owner =
                        read.get(&joint.page).and_then(|r| r.as_ref().ok()).filter(|_| !pages.contains(&joint.page));
                    let found = owner.and_then(|o| {
                        let panel = o.page.panels.iter().find(|p| p.id == joint.other)?;
                        Some((o, panel, o.placed.panel(&joint.other)?))
                    });
                    if let Some((owner, panel, placed)) = found {
                        out.arts.push(one(owner, panel, placed, Some(here), &coarse));
                    }
                }
                // つながらなかった続きのコマには、絵がない
                None if panel.continues.is_some() => {}
                joint => {
                    let other = joint.as_ref().and_then(|j| read.get(&j.page)?.as_ref().ok());
                    out.arts.push(one(here, panel, placed, other, &coarse));
                }
            }
        }
    }
    Ok(out)
}

fn one(
    here: &Read,
    panel: &Panel,
    placed: &PlacedPanel,
    other: Option<&Read>,
    coarse: impl Fn(&Path, &Fit) -> bool,
) -> Art {
    let (a, clip) = (&here.placed, &placed.shape.clip);
    let joint = placed.joint.as_ref();
    let area = joint.map_or_else(|| clip.clone(), |j| j.whole(clip, a.size[0]));
    let pixels = |dpi| Fit::needed(&area, panel.zoom, dpi);
    // これから用意する、ちょうどの大きさの絵を置いたときの位置で表す
    let fit = Fit::new(pixels(MONO_DPI).map(|v| v as f32), &area, panel.focus, panel.zoom, panel.flip);
    let share = |rect: [f32; 4]| fit.rect_to_image(rect).map(|v| round(v, 3));

    let own = covering(a, clip, 0.0).into_iter();
    let mut balloons: Vec<_> = own.map(|(target, rect)| Covered { page: None, target, rect: share(rect) }).collect();
    let mut lines = spoken(here, &panel.id, None);
    if let (Some(joint), Some(other)) = (joint, other) {
        // 向かいのページの座標を、このページに合わせる
        let by = if joint.fold(a.size[0]) > 0.0 { a.size[0] } else { -other.placed.size[0] };
        let page = Some(joint.page);
        let theirs = covering(&other.placed, &joint.clip, by).into_iter();
        let theirs = theirs.map(|(target, rect)| Covered { page, target, rect: share(rect) });
        let theirs = (theirs.collect::<Vec<_>>(), spoken(other, &joint.other, page));
        // 先のページから読む
        let at = |len| if joint.page < here.page.number { 0 } else { len };
        balloons.splice(at(balloons.len())..at(balloons.len()), theirs.0);
        lines.splice(at(lines.len())..at(lines.len()), theirs.1);
    }

    let [l, t, r, b] = area.bounds();
    let (mut left, mut right) = (0.0, a.size[0]);
    if let Some(joint) = joint {
        if joint.fold(a.size[0]) > 0.0 { right *= 2.0 } else { left = -right }
    }
    let on_page = [l.max(left), t.max(0.0), r.min(right), b.min(a.size[1])];
    let visible = fit.rect_to_image(on_page);
    let cut = [visible[0], visible[1], 1.0 - visible[2], 1.0 - visible[3]].iter().any(|v| *v > WHOLE);
    let on_image = |p: &[f32; 2]| fit.to_image(*p).map(|v| round(v, 3));
    let outline = joint.map_or_else(|| clip.clone(), |j| j.outline(clip, a.size));
    let shape = if is_rectangle(&outline) { vec![] } else { outline.0.iter().map(on_image).collect() };

    let image = panel.image.as_ref().map(|path| Picture {
        path: path.to_string_lossy().replace('\\', "/"),
        size: placed.whole.map(|f| f.image.map(|v| v as u32)),
        dpi: placed.whole.map(|f| round(f.dpi(), 0)),
        aspect: placed.whole.map(|f| round(f.image[0] / f.image[1], 3)),
        shown: placed.whole.map(|f| f.rect_to_image(on_page).map(|v| round(v, 3))),
    });
    let state = match (&placed.image, &panel.image, &panel.art) {
        (Some((path, now)), ..) if coarse(path, now) => State::LowResolution,
        (Some(_), ..) => State::Ready,
        (None, Some(_), _) => State::Missing,
        (None, None, Some(_)) => State::Waiting,
        (None, None, None) => State::Unwritten,
    };
    let aspect = (r - l) / (b - t);
    let notes = placed.whole.iter().flat_map(|now| {
        [
            shape_note(now, panel.zoom, aspect),
            (state == State::Ready).then(|| dpi_note(now, panel.zoom, pixels(COLOR_DPI))).flatten(),
        ]
    });
    Art {
        page: here.page.number,
        panel: panel.id.clone(),
        joined: joint.map(|j| Joined { page: j.page, panel: j.other.clone() }),
        state,
        art: panel.art.as_ref().map(|t| t.trim().to_owned()),
        image,
        notes: notes.flatten().collect(),
        lines,
        size_mm: [r - l, b - t].map(|v| round(v, 1)),
        aspect: round(aspect, 3),
        pixels: Pixels {
            color_suggested: pixels(COLOR_DPI * ROOM),
            mono_suggested: pixels(MONO_DPI * ROOM),
            color_350dpi: pixels(COLOR_DPI),
            mono_600dpi: pixels(MONO_DPI),
        },
        balloons,
        visible: cut.then(|| visible.map(|v| round(v, 3))),
        shape,
        fold: joint.map(|j| round(fit.to_image([j.fold(a.size[0]), t])[0], 3)),
        cutout: panel.cutout.is_some(),
    }
}

/// 今の画像の形が、コマの形（`aspect`）と大きく違うか
fn shape_note(now: &Fit, zoom: f32, aspect: f32) -> Option<Note> {
    let [w, h] = now.kept(zoom);
    if w.min(h) >= KEPT {
        return None;
    }
    let side = if w < h { tr!("幅", "width") } else { tr!("高さ", "height") };
    let (kept, have, need) = (w.min(h) * 100.0, ratio(now.image[0] / now.image[1]), ratio(aspect));
    Some(Note {
        kind: NoteKind::ShapeMismatch,
        message: trf!(
            "絵とコマの縦横比が大きく違い、絵の{side}の約{kept:.0}%しかコマに入りません（横:縦は今の絵が{have}、必要なのは{need}）",
            "The picture's aspect ratio is far from the panel's, so only about {kept:.0}% of its {side} fits (width:height is {have}; {need} is needed)"
        ),
        hint: tr!(
            "意図したとおりなら、そのままで構いません。違うなら、focus で見せる所を選ぶか、コマの形を絵に近づけるか、必要な縦横比で絵を用意し直してください",
            "Leave it if this is intentional. Otherwise, choose what to show with focus, reshape the panel to suit the picture, or remake the picture at the needed aspect ratio"
        )
        .into(),
    })
}

/// カラーの絵が、印刷の目安に届かないか。わずかな不足は知らせない。`needed` は、届くのに要る寸法（px）
fn dpi_note(now: &Fit, zoom: f32, [w, h]: [u32; 2]) -> Option<Note> {
    let dpi = now.dpi().round();
    let closer = if zoom > 1.0 { tr!("zoom を下げるか、", "lower zoom, ") } else { "" };
    (dpi < COLOR_DPI * NEARLY).then(|| Note {
        kind: NoteKind::BelowColorDpi,
        message: trf!(
            "カラー印刷の目安{COLOR_DPI:.0}dpiに足りません（仕上がりで約{dpi:.0}dpi）",
            "Below the {COLOR_DPI:.0} dpi recommended for color printing (about {dpi:.0} dpi at print size)"
        ),
        hint: trf!(
            "印刷するなら、{closer}コマを小さくするか、幅{w}px以上、高さ{h}px以上の絵に差し替えてください",
            "For print, {closer}shrink the panel, or use a picture at least {w} px wide and {h} px high"
        ),
    })
}

/// 縦横比を `1.50:1` や `1:1.50` の形で書く
pub fn ratio(aspect: f32) -> String {
    if aspect >= 1.0 { format!("{aspect:.2}:1") } else { format!("1:{:.2}", 1.0 / aspect) }
}

/// `clip` に重なるフキダシと、その範囲。横に `by` ずらす。ほかのコマや、ページに直接置いたものも入る
fn covering(a: &Arrangement, clip: &Polygon, by: f32) -> Vec<(String, [f32; 4])> {
    let moved = |b: &PlacedBalloon| {
        let [l, t, r, bottom] = b.rect();
        let [l, r] = [l + by, r + by];
        let shape = Polygon(vec![[l, t], [r, t], [r, bottom], [l, bottom]]);
        // 枠で切るフキダシは、入っているコマの外には出ない
        let out = b.clip.as_ref().is_some_and(|own| {
            let own = Polygon(own.0.iter().map(|[x, y]| [x + by, *y]).collect());
            !own.inset(1.0).overlaps(clip)
        });
        (!out && shape.overlaps(clip)).then(|| {
            let [cl, ct, cr, cb] = clip.bounds();
            (b.target(), [l.max(cl), t.max(ct), r.min(cr), bottom.min(cb)])
        })
    };
    a.balloons.iter().filter_map(moved).collect()
}

/// コマの中のセリフ。読む順で、改行とルビの読みを除く
fn spoken(read: &Read, panel: &str, page: Option<u32>) -> Vec<Line> {
    let inside = read.placed.balloons.iter().filter(|b| b.panel == panel);
    let line = |b: &PlacedBalloon| {
        let wide = |c: Option<char>| c.is_none_or(crate::latin::is_wide);
        let text = b.text.line_texts.iter().fold(String::new(), |all, line| {
            // 英語の行の間は、空白で分ける
            let space = !all.is_empty() && !wide(all.chars().next_back()) && !wide(line.chars().next());
            all + if space { " " } else { "" } + line
        });
        Line { page, target: b.target(), text }
    };
    inside.map(line).collect()
}

/// 辺が縦と横だけの四角か
fn is_rectangle(shape: &Polygon) -> bool {
    let [l, t, r, b] = shape.bounds();
    const NEAR: f32 = 0.05;
    let on = |v: f32, ends: [f32; 2]| ends.iter().any(|e| (v - e).abs() < NEAR);
    shape.0.len() == 4 && shape.0.iter().all(|[x, y]| on(*x, [l, r]) && on(*y, [t, b]))
}
