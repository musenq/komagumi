//! 自動検査。配置を調べ、場所と直し方を返す。

use serde_json::{Value, json};

use crate::balloon::Toward;
use crate::compose::{Arrangement, PlacedBalloon, PlacedCutout, PlacedPanel, Q, reach};
use crate::diagnostic::{Diagnostic, Rule};
use crate::edit::{Edit, round};
use crate::layout::{PanelShape, Place, Point, Polygon, beyond, borders};
use crate::manuscript::{Balloon, Cutout, Direction, Edge, PageGutter, PageSetup, Panel, Row, Shape, TailTo};
use crate::scene::flatten;
use crate::spread::{Joint, binding};
use crate::{Page, Project, balloon, lock};

/// 裁断のずれを見込み、文字を置かない幅（mm）
const SAFE: f32 = 3.0;
/// 印刷で粗く見え始める目安
pub const MIN_DPI: f32 = 200.0;
/// 読みにくくなる大きさ（級）
const MIN_SIZE: f32 = 12.0;
/// `focus` とコマの中心のずれを、見えている範囲に対してどこまで黙って許すか
const FOCUS_SLACK: f32 = 0.1;
/// 切れたとみなさない誤差（mm）
const TOLERANCE: f32 = 0.1;
/// 見せたい範囲を隠してもよい割合
const COVER: f32 = 0.1;
/// 見せたい範囲にまったくかからない置き場所を、少しかかる一番近い置き場所より、どこまで遠くても選ぶか（mm）。
/// 手元の作品で、フキダシを顔に重ねた約2000通りを調べると、94%はこの差までに見つかった。
/// 描いて比べると、これより遠い所では、顔の反対側や隣のコマへ移るものが混じり、話者から離れて見えた
const FARTHER: f32 = 10.0;
/// 描き文字がコマの外に出てもよい割合
const ACROSS: f32 = 0.05;
/// 1ページのコマの数の目安
const MANY: usize = 8;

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
        cutout(a, placed, panel, &mut keepouts, &mut out);
    }
    for (i, (placed, source)) in a.balloons.iter().zip(&page.balloons).enumerate() {
        if source.untranslated {
            out.push(Diagnostic::new(
                Rule::Untranslated,
                placed.target(),
                tr!(
                    "英語のセリフが未翻訳のため、日本語のまま表示されています",
                    "No English text yet; displaying the Japanese text"
                ),
                tr!(
                    "英語版として text を入力してください。英語版に表示しない場合は only = \"ja\" を指定します",
                    "Add English text for the English edition, or set only = \"ja\" to omit this balloon from the English edition"
                ),
            ));
        }
        text(a, placed, source, &mut out);
        near_edge(a, placed, &mut out);
        across_panel(a, i, source, &keepouts, &mut out);
        cut_text(a, i, &keepouts, &mut out);
        let drawn = page.panels.iter().any(|p| p.id == placed.panel && (p.image.is_some() || p.cutout.is_some()));
        tail(a, i, source, drawn, &keepouts, &mut out);
        covers(a, i, source, &keepouts, &mut out);
        overlap(a, i, &keepouts, &mut out);
        over_number(a, i, &keepouts, &mut out);
        crossing(a, i, &keepouts, &mut out);
        neck(a, i, &keepouts, &mut out);
    }
    order(a, project.book.page.direction, &mut out);
    many_panels(page, &mut out);
    gap_order(page, &project.book.page, &mut out);
    out.extend(lock::check(&project.root, &a.fonts));
    out
}

/// 紙に印刷して、本にするときだけ困ること
pub fn printing(project: &Project, page: &Page, a: &Arrangement) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let setup = &project.book.page;
    bleed_binding(page, setup, a, &mut out);
    on_fold(a, &mut out);
    for b in &a.balloons {
        in_margin(a, b, setup, &mut out);
    }
    out.extend(page.panels.iter().filter_map(|p| Some(awaiting(&p.id, p.waiting()?))));
    page_count(project, page, &mut out);
    out
}

/// 絵を入れ忘れたまま仕上げないための知らせ。描く内容を消せば済むとは書かない
fn awaiting(panel: &str, art: &str) -> Diagnostic {
    Diagnostic::new(
        Rule::AwaitingArt,
        panel,
        trf!("絵がまだ入っていません（絵待ち：{}）", "No artwork yet (awaiting art: {})", brief(art)),
        tr!(
            "art の内容の絵を用意し、image に指定してください。必要な縦横比と画素数は komagumi art（MCPでは get_art_list）で分かります",
            "Prepare artwork matching art and set it with image. Run komagumi art (get_art_list in MCP) for the required aspect ratio and pixel size"
        ),
    )
}

/// 長い文を、1行の短い文にする
fn brief(text: &str) -> String {
    const LONG: usize = 40;
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(LONG) {
        Some((end, _)) => line[..end].trim_end().to_owned() + tr!("…", "..."),
        None => line,
    }
}

fn set(target: &str, key: &str, value: Value) -> Edit {
    Edit::Set { target: target.into(), values: [(key.to_string(), value)].into_iter().collect() }
}

fn pair(p: Point) -> Value {
    json!([round(p[0], 2), round(p[1], 2)])
}

/// ページ上の位置を、`at` と `tail_to` の値に変える
fn ratio(base: &PanelShape, p: Point) -> Point {
    base.frame.ratio(p)
}

fn image<'a>(
    a: &Arrangement,
    placed: &'a PlacedPanel,
    panel: &'a Panel,
    keepouts: &mut Vec<Keepout<'a>>,
    out: &mut Vec<Diagnostic>,
) {
    // 絵がまだなくても、左右のコマの形がそろっているかは分かる
    if let Some(joint) = placed.joint.as_ref().filter(|j| j.continues && placed.waiting.is_some()) {
        joint_step(a, placed, joint, out);
    }
    let Some(fit) = &placed.whole else { return };
    let (id, clip) = (&panel.id, &placed.shape.clip);
    if let Some(joint) = placed.joint.as_ref().filter(|j| j.continues) {
        // 絵のことは、絵の書いてあるページで知らせる
        joint_step(a, placed, joint, out);
        return;
    }

    let shown = fit.center();
    let far = |i: usize| (panel.focus[i] - shown[i]).abs() * fit.image[i] > fit.view[i] * FOCUS_SLACK;
    if far(0) || far(1) {
        let v = fit.visible(clip, a.size);
        out.push(
            Diagnostic::new(
                Rule::FocusStopped,
                id,
                trf!(
                    "画像の端に達したため、focus = [{:.2}, {:.2}] をコマの中心に配置できません。\
                     表示範囲は画像の横{:.2}〜{:.2}、縦{:.2}〜{:.2}です",
                    "Reached the image edge, so focus = [{:.2}, {:.2}] cannot be centered in the panel (visible range: {:.2} to {:.2} horizontally, {:.2} to {:.2} vertically)",
                    panel.focus[0], panel.focus[1], v[0], v[2], v[1], v[3]
                ),
                trf!(
                    "さらに移動するには zoom を上げてください。現在の表示で問題なければ focus = [{:.2}, {:.2}] に変更してください",
                    "Increase zoom to pan further, or set focus = [{:.2}, {:.2}] if the current framing looks fine",
                    shown[0], shown[1]
                ),
            )
            .fix(set(id, "focus", pair(shown))),
        );
    }

    for k in &panel.keepout {
        let rect = fit.rect_to_page(k.rect);
        let whole = match &placed.joint {
            Some(joint) => joint.holds(clip, a.size[0], inner(rect)),
            None => shown_whole(a, rect, clip),
        };
        if !whole {
            out.push(Diagnostic::new(
                Rule::KeepoutCut,
                id,
                trf!(
                    "保護領域 keepout「{}」がコマまたはページの端で切れています",
                    "Protected area (keepout) \"{}\" is clipped by the panel or page edge",
                    k.label
                ),
                tr!(
                    "focus を寄せる、zoom を下げる、コマを広げる、bleed を外すのいずれかで調整してください",
                    "Shift focus toward it, lower zoom, enlarge the panel, or remove bleed"
                ),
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
            (
                trf!("zoom を{enough:.2}以下に下げるか", "Lower zoom to {enough:.2} or less"),
                Some(set(id, "zoom", json!(round(enough, 2)))),
            )
        } else {
            (
                trf!(
                    "コマを今の{:.0}%以下に小さくするか",
                    "Shrink the panel to {:.0}% or less of its current size",
                    (dpi / MIN_DPI * 100.0 + 0.01).floor()
                ),
                None,
            )
        };
        out.push(
            Diagnostic::new(
                Rule::LowResolution,
                id,
                trf!(
                    "画像の解像度が低めです（仕上がりで約{dpi:.0}dpi、目安は{MIN_DPI:.0}dpi以上）",
                    "Image resolution is low (about {dpi:.0} dpi at print size; at least {MIN_DPI:.0} dpi recommended)"
                ),
                trf!(
                    "{smaller}、{w:.0}×{h:.0}px以上の画像に差し替えてください",
                    "{smaller}, or replace the image with one at least {w:.0} x {h:.0} px"
                ),
            )
            .fix(fix),
        );
    }
}

/// 見開きの絵の、上と下の辺が、谷間でそろっているか
fn joint_step(a: &Arrangement, placed: &PlacedPanel, joint: &Joint, out: &mut Vec<Diagnostic>) {
    let Some(steps) = joint.steps(&placed.shape, a.size[0]) else { return };
    let (page, other) = (joint.page, &joint.other);
    let part = |name: &str, step: f32| {
        let way = if step > 0.0 { tr!("下", "lower") } else { tr!("上", "higher") };
        (step.abs() > TOLERANCE)
            .then(|| trf!("{name}の辺が{:.1}mm{way}", "the {name} edge is {:.1} mm {way}", step.abs()))
    };
    let parts: Vec<_> =
        [part(tr!("上", "top"), steps[0]), part(tr!("下", "bottom"), steps[1])].into_iter().flatten().collect();
    let parts = parts.join(tr!("、", ", and "));
    out.push(Diagnostic::new(
        Rule::SpreadStep,
        &placed.id,
        trf!(
            "見開きの画像がのど側でずれています。向かいの{page}ページの「{other}」より{}にずれています",
            "Spread image does not align at the spine compared with \"{other}\" on facing page {page}: {}",
            parts
        ),
        tr!(
            "左右のページで段の height、gap_below、slant、コマの bleed、[layout] の top をそろえてください。意図的に段差を付ける場合はそのままで問題ありません",
            "Match row height, gap_below, slant, panel bleed, and [layout] top across both pages. Safe to ignore if the offset is intentional"
        ),
    ));
}

/// 誤差のぶんだけ小さくした範囲
fn inner(rect: Rect) -> Rect {
    [rect[0] + TOLERANCE, rect[1] + TOLERANCE, rect[2] - TOLERANCE, rect[3] - TOLERANCE]
}

/// 見せたい範囲が、`clip` とページの中に全部入っているか
fn shown_whole(a: &Arrangement, rect: Rect, clip: &Polygon) -> bool {
    let [l, t, r, b] = inner(rect);
    let on_page = l >= 0.0 && t >= 0.0 && r <= a.size[0] && b <= a.size[1];
    on_page && [[l, t], [r, t], [r, b], [l, b]].iter().all(|p| clip.contains(*p))
}

/// 枠線より手前に描く絵
fn cutout<'a>(
    a: &'a Arrangement,
    placed: &'a PlacedPanel,
    panel: &'a Panel,
    keepouts: &mut Vec<Keepout<'a>>,
    out: &mut Vec<Diagnostic>,
) {
    let (Some(cut), Some(source)) = (&placed.cutout, &panel.cutout) else { return };
    let id = &panel.id;
    let change = |with: Cutout| set(id, "cutout", with.value());
    if !cut.figure.clear {
        out.push(Diagnostic::new(
            Rule::CutoutOpaque,
            id,
            trf!(
                "cutout の画像 {} に透過領域がないため、矩形のまま枠に重なります",
                "Cutout image {} has no transparent area and will overlap the panel frame as a solid rectangle",
                source.image.display()
            ),
            tr!(
                "人物などを切り抜いて背景を透過したPNGまたはWebPに差し替えてください。通常の画像は image に指定します",
                "Replace it with a PNG or WebP with a transparent background, or use image for standard panel artwork"
            ),
        ));
        return;
    }

    let missing = cut_edges(a, placed, cut, &source.edges);
    if !missing.is_empty() {
        let names: Vec<_> = missing.iter().map(|e| e.name()).collect();
        let edges = source.edges.iter().chain(&missing).copied().collect();
        out.push(
            Diagnostic::new(
                Rule::CutoutCut,
                id,
                trf!(
                    "枠から飛び出した部分が {} の辺の延長線上で直線的に切れています",
                    "The breakout portion is clipped along the extended {} edge",
                    names.join(tr!(" と ", " and "))
                ),
                tr!(
                    "cutout の edges にその辺を追加するか、at と height を調整してコマ幅に収めてください",
                    "Add that edge to cutout edges, or adjust at and height to keep it within the panel"
                ),
            )
            .fix(change(Cutout { edges, ..source.clone() })),
        );
    }

    // 隣のコマの顔などを隠していないか。あとに書いたコマの飛び出す絵は、この絵の上に描く
    let order = |id: &str| a.panels.iter().position(|p| p.id == id);
    let others =
        a.panels.iter().filter(|p| p.id != *id).flat_map(|p| p.keepout.iter().enumerate().map(move |k| (p, k)));
    let others = others.filter(|(p, (i, _))| *i < p.behind || order(&p.id) < order(id));
    let others: Vec<_> = others.map(|(p, (_, k))| (p.id.as_str(), k)).collect();
    let hides = |clip: &Polygon, rect: Rect| {
        let seen = samples(rect).filter(|p| clip.contains(*p) && cut.figure.covers(cut.fit.to_image(*p))).count();
        seen as f32 / (SAMPLES * SAMPLES) as f32
    };
    let hidden: Vec<_> = others.iter().filter(|(_, k)| hides(&cut.clip, k.1) > COVER).collect();
    let mut fix = (!hidden.is_empty()).then(|| {
        // 飛び出す辺を1つだけ減らす。だめなら全部やめる
        let less = source.edges.iter().map(|e| source.edges.iter().copied().filter(|o| o != e).collect());
        let border = if placed.border { a.border } else { 0.0 };
        let clear = |edges: &Vec<Edge>| {
            let clip = reach(&placed.shape, edges, border, a.size, a.bleed);
            others.iter().all(|(_, k)| hides(&clip, k.1) <= COVER) && cut_edges(a, placed, cut, edges).is_empty()
        };
        let edges = less.chain([vec![]]).find(clear)?;
        Some(change(Cutout { edges, ..source.clone() }))
    });
    for (panel, (label, rect)) in hidden {
        out.push(
            Diagnostic::new(
                Rule::CoversKeepout,
                id,
                trf!(
                    "飛び出し画像がコマ「{panel}」の保護領域「{label}」を{:.0}%隠しています",
                    "Breakout image covers {:.0}% of protected area (keepout) \"{label}\" in panel \"{panel}\"",
                    hides(&cut.clip, *rect) * 100.0
                ),
                tr!(
                    "cutout の at や height で飛び出し量を抑えるか、edges から辺を外すか、隣のコマの focus を調整してください",
                    "Reduce the overhang with cutout at or height, remove an edge from edges, or adjust focus on the neighboring panel"
                ),
            )
            .fix(fix.take().flatten()),
        );
    }

    for k in &source.keepout {
        let rect = cut.fit.rect_to_page(k.rect);
        if !shown_whole(a, rect, &cut.clip) {
            out.push(Diagnostic::new(
                Rule::KeepoutCut,
                id,
                trf!(
                    "cutout の保護領域「{}」がコマ枠またはページの端で切れています",
                    "Cutout protected area (keepout) \"{}\" is clipped by the panel frame or page edge",
                    k.label
                ),
                tr!(
                    "cutout の at と height を調整するか、edges に切れている側の辺を追加してください",
                    "Adjust cutout at and height, or add the clipping edge to edges"
                ),
            ));
        }
        keepouts.push(Keepout { panel: id, label: &k.label, rect });
    }

    let dpi = cut.fit.dpi();
    if dpi.round() < MIN_DPI {
        let (_, height) = cut.place(&placed.shape.frame);
        let enough = (height * dpi / MIN_DPI * 100.0).floor() / 100.0;
        let smaller = Cutout { height: Some(enough), ..source.clone() };
        // コマの絵に重ねているときは、コマの絵の注意と同じ直し方になる
        let own = source.at.is_some() || source.height.is_some();
        out.push(
            Diagnostic::new(
                Rule::LowResolution,
                id,
                trf!(
                    "cutout 画像の解像度が低めです（仕上がりで約{dpi:.0}dpi、目安は{MIN_DPI:.0}dpi以上）",
                    "Cutout image resolution is low (about {dpi:.0} dpi at print size; at least {MIN_DPI:.0} dpi recommended)"
                ),
                trf!(
                    "height を{enough:.2}以下に下げるか、より高解像度の画像に差し替えてください",
                    "Lower height to {enough:.2} or less, or replace the image with a higher-resolution file"
                ),
            )
            .fix((own && enough > 0.0).then(|| change(smaller))),
        );
    }
}

/// `open` の辺から飛び出した所が、ほかの辺の延長で目に見えて切れるなら、その辺
fn cut_edges(a: &Arrangement, placed: &PlacedPanel, cut: &PlacedCutout, open: &[Edge]) -> Vec<Edge> {
    /// 切れたとみなす広さ（mm²）と、辺からの遠さ（mm）
    const AREA: f32 = 6.0;
    const FAR: f32 = 0.5;
    let (opened, closed): (Vec<_>, Vec<_>) = placed.shape.edges().into_iter().partition(|(e, _)| open.contains(e));
    let outside: Vec<Point> = cut
        .figure
        .cells()
        .map(|p| cut.fit.to_page(p))
        .filter(|p| (0.0..=a.size[0]).contains(&p[0]) && (0.0..=a.size[1]).contains(&p[1]))
        .filter(|p| opened.iter().any(|(_, line)| beyond(*line, *p) > FAR))
        .collect();
    let cell = (cut.figure.cell() * cut.fit.scale).powi(2);
    let mut found: Vec<Edge> = Vec::new();
    for (edge, line) in closed {
        let count = outside.iter().filter(|p| beyond(line, **p) > FAR).count();
        if count as f32 * cell > AREA && !found.contains(&edge) {
            found.push(edge);
        }
    }
    found
}

fn text(a: &Arrangement, b: &PlacedBalloon, source: &Balloon, out: &mut Vec<Diagnostic>) {
    let target = b.target();
    let full = balloon::fullness(b.form, b.radius, &b.text);
    if full > 1.0 {
        let need = balloon::auto_radius(b.form, &b.text, b.font_size).map(|r| (r * 20.0).ceil() / 10.0);
        let scale = (source.font_scale / full * 100.0).floor() / 100.0;
        out.push(
            Diagnostic::new(
                Rule::TextOverflow,
                &target,
                trf!(
                    "文字がフキダシからはみ出しています（現在のサイズは{:.1}×{:.1}mm、余白を含め必要なサイズは{:.1}×{:.1}mm）",
                    "Text overflows the balloon (current size: {:.1} x {:.1} mm; needed with padding: {:.1} x {:.1} mm)",
                    b.radius[0] * 2.0,
                    b.radius[1] * 2.0,
                    need[0],
                    need[1]
                ),
                tr!(
                    "size を広げる（または省略する）、font_scale を下げる、改行位置を調整するのいずれかで修正してください",
                    "Increase size (or omit it), lower font_scale, or adjust line breaks"
                ),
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
                trf!(
                    "フォント「{}」に収録されていない文字が含まれています: {chars}",
                    "Font \"{}\" does not include these characters: {chars}",
                    font.name
                ),
                tr!(
                    "別の表記に言い換えるか、その文字を収録しているフォントのスタイルを指定してください",
                    "Reword the text, or switch to a style whose font supports these characters"
                ),
            ));
        }
    }

    let over = shortage(a, b.text_rect());
    if over > 0.0 {
        let at = inward(a, b);
        out.push(
            Diagnostic::new(
                Rule::OutOfPage,
                &target,
                trf!(
                    "文字がページの端から{SAFE}mm以内にあり、裁断で切れるおそれがあります（{over:.1}mm不足）",
                    "Text is within {SAFE} mm of the page edge and may be cut off during trimming ({over:.1} mm too close)"
                ),
                if at.is_some() {
                    tr!("at を内側に動かしてください", "Move it inward with at")
                } else {
                    tr!(
                        "文字がページに収まりません。改行するか font_scale を下げてください",
                        "Text does not fit on the page. Add line breaks or lower font_scale"
                    )
                },
            )
            .fix(at),
        );
    }

    let q = b.font_size / Q;
    if q < MIN_SIZE - 0.01 {
        let scale = (source.font_scale * MIN_SIZE / q * 100.0).ceil() / 100.0;
        out.push(
            Diagnostic::new(
                Rule::TextTooSmall,
                &target,
                trf!(
                    "文字が小さすぎます（{q:.1}級、目安は{MIN_SIZE:.0}級以上）",
                    "Text is too small ({q:.1} Q; at least {MIN_SIZE:.0} Q recommended; 1 Q = 0.25 mm)"
                ),
                tr!("font_scale かスタイルの size を上げてください", "Increase font_scale or the style's size"),
            )
            .fix(set(&b.id, "font_scale", json!(round(scale, 2)))),
        );
    }
}

/// 紙の端から離す幅に、どれだけ足りないか。足りていれば0以下
fn shortage(a: &Arrangement, [l, t, r, b]: Rect) -> f32 {
    let [w, h] = a.size;
    [SAFE - l, SAFE - t, r - (w - SAFE), b - (h - SAFE)].into_iter().fold(f32::MIN, f32::max)
}

/// 文字と、入るならフキダシの形も、紙の端から離れる所へ動かす編集命令
fn inward(a: &Arrangement, b: &PlacedBalloon) -> Option<Edit> {
    let fits = |half: Point| [0, 1].iter().all(|&i| half[i] * 2.0 <= a.size[i] - SAFE * 2.0);
    let half = [b.radius, [b.text.width / 2.0, b.text.height / 2.0]].into_iter().find(|half| fits(*half))?;
    moved_into(a, b, [SAFE, SAFE, a.size[0] - SAFE, a.size[1] - SAFE], half)
}

/// 中心から `half` の範囲が `room` に収まる所へ動かす編集命令。入らなければ `None`
fn moved_into(a: &Arrangement, b: &PlacedBalloon, room: Rect, half: Point) -> Option<Edit> {
    if [0, 1].iter().any(|&i| half[i] * 2.0 > room[i + 2] - room[i]) {
        return None;
    }
    let place = [0, 1].map(|i| {
        let moved = b.center[i].clamp(room[i] + half[i], room[i + 2] - half[i]);
        // 丸めても内側に残るよう、少し余分に寄せる
        if moved == b.center[i] { moved } else { moved + (moved - b.center[i]).signum() }
    });
    a.base(&b.panel).map(|p| set(&b.id, "at", pair(ratio(p, place))))
}

/// 裁断で形が欠けるフキダシ
fn near_edge(a: &Arrangement, b: &PlacedBalloon, out: &mut Vec<Diagnostic>) {
    let Some(body) = balloon::body(b.form, b.center, b.radius).map(|p| b.shown(flatten(&p))) else { return };
    // 文字まで端に近いときは、そちらのエラーで知らせている
    if shortage(a, b.text_rect()) > 0.0 || shortage(a, body.bounds()) <= 0.0 {
        return;
    }
    out.push(
        Diagnostic::new(
            Rule::BalloonNearEdge,
            b.target(),
            trf!(
                "フキダシがページの端から{SAFE}mm以内にあり、裁断で欠けるおそれがあります",
                "Balloon is within {SAFE} mm of the page edge and may be cut off during trimming"
            ),
            tr!(
                "at を内側に動かすか、font_scale や size で小さくしてください。意図的にページ外へ出す場合はそのままで問題ありません",
                "Move it inward with at, or shrink it with font_scale or size. Safe to ignore if it is meant to run off the page"
            ),
        )
        .fix(inward(a, b)),
    );
}

/// `center` に置いた文字のうち、コマの外に出る割合
fn outside(b: &PlacedBalloon, center: Point, clip: &Polygon) -> f32 {
    let lines = b.text.lines.iter().map(|line| {
        let hits = samples(*line)
            .filter(|p| {
                let [x, y] = b.text.place(*p);
                !clip.contains([center[0] + x, center[1] + y])
            })
            .count();
        hits as f32 / (SAMPLES * SAMPLES) as f32
    });
    lines.fold(0.0, f32::max)
}

/// コマの枠にかかる、ページに直接置いた描き文字
fn across_border(a: &Arrangement, b: &PlacedBalloon, out: &mut Vec<Diagnostic>) {
    let hit = a.panels.iter().find(|p| {
        let out = outside(b, b.center, &p.shape.clip);
        let touches = b.text.shapes(0.0).iter().any(|s| {
            Polygon(s.0.iter().map(|q| [q[0] + b.center[0], q[1] + b.center[1]]).collect()).overlaps(&p.shape.clip)
        });
        touches && out > ACROSS
    });
    if let Some(panel) = hit {
        out.push(Diagnostic::new(
            Rule::TextAcrossPanel,
            b.target(),
            trf!("文字がコマ「{}」の枠に重なっています", "Text overlaps the frame of panel \"{}\"", panel.id),
            tr!(
                "at を動かすか、layout の top を増やしてコマの上部余白を広げてください。意図的にまたがせる場合はそのままで問題ありません",
                "Move it with at, or increase top in [layout] for more space above the panels. Safe to ignore if crossing the frame is intentional"
            ),
        ));
    }
}

/// コマの境をまたぐ描き文字
fn across_panel(a: &Arrangement, index: usize, source: &Balloon, keepouts: &[Keepout], out: &mut Vec<Diagnostic>) {
    let b = &a.balloons[index];
    if b.shape() != Shape::None {
        return;
    }
    let Some(panel) = a.panel(&b.panel) else { return across_border(a, b, out) };
    if outside(b, b.center, &panel.shape.clip) <= ACROSS {
        return;
    }
    let (what, meant) = if b.clip.is_some() {
        (tr!("枠で切れています", "is clipped by the frame"), tr!("切る", "be clipped"))
    } else {
        (tr!("外にはみ出しています", "extends outside the frame"), tr!("またがせる", "cross the frame"))
    };
    out.push(
        Diagnostic::new(
            Rule::TextAcrossPanel,
            b.target(),
            trf!("文字がコマ「{}」の{what}", "Text {what} of panel \"{}\"", b.panel),
            trf!(
                "at を内側に動かすか、font_scale で小さくするか、angle を調整してください。意図的に{meant}場合はそのままで問題ありません",
                "Move it inward with at, shrink it with font_scale, or adjust angle. Safe to ignore if it is meant to {meant}"
            ),
        )
        .fix(move_away(a, index, keepouts))
        .fix(shrink(a, index, source, &panel.shape, keepouts)),
    );
}

/// コマの枠で切れて、読めないセリフ
fn cut_text(a: &Arrangement, index: usize, keepouts: &[Keepout], out: &mut Vec<Diagnostic>) {
    let b = &a.balloons[index];
    let Some(clip) = b.clip.as_ref().filter(|_| b.shape() != Shape::None) else { return };
    if outside(b, b.center, clip) == 0.0 {
        return;
    }
    // つないだものは、先に書いたほうの clip で決まる
    let first = &a.balloons[a.joined(index)[0]];
    out.push(
        Diagnostic::new(
            Rule::TextCut,
            b.target(),
            trf!("文字がコマ「{}」の枠で切れています", "Text is clipped by the frame of panel \"{}\"", first.panel),
            tr!(
                "at を内側に動かすか、改行や font_scale で小さくするか、clip を解除して枠外にも描画されるようにしてください",
                "Move it inward with at, shrink it with line breaks or font_scale, or remove clip to let it extend outside the frame"
            ),
        )
        .fix(move_away(a, index, keepouts))
        .fix(set(&first.id, "clip", Value::Null)),
    );
}

/// 描き文字を、コマに収まるまで小さくする編集命令。なるべく今の場所のまま、だめなら動かして、大きさを残す
fn shrink(a: &Arrangement, index: usize, source: &Balloon, panel: &PanelShape, keepouts: &[Keepout]) -> Option<Edit> {
    let b = &a.balloons[index];
    let sizes = (1..=14).filter_map(|i| {
        let scale = round(source.font_scale * (1.0 - i as f32 * 0.05), 2);
        let k = scale as f32 / source.font_scale;
        let small = PlacedBalloon {
            text: b.text.scaled(k),
            radius: b.radius.map(|r| r * k),
            font_size: b.font_size * k,
            ..b.clone()
        };
        (small.font_size / Q >= MIN_SIZE).then_some((scale, small))
    });
    let sizes: Vec<_> = sizes.collect();
    let stay =
        sizes.iter().find(|(_, s)| outside(s, s.center, &panel.clip) == 0.0 && shortage(a, s.text_rect()) <= 0.0);
    if let Some((scale, _)) = stay {
        return Some(set(&b.id, "font_scale", json!(scale)));
    }
    let limits = [tail_hits(b, b.center, b.tip, keepouts).len(), crossed(a, index, b, b.center, b.tip).len()];
    sizes.iter().find_map(|(scale, small)| {
        let place = free_place(a, index, small, panel, keepouts, limits)?;
        let values = [("at".to_string(), place), ("font_scale".to_string(), json!(scale))];
        Some(Edit::Set { target: b.id.clone(), values: values.into_iter().collect() })
    })
}

fn tail(a: &Arrangement, index: usize, source: &Balloon, drawn: bool, keepouts: &[Keepout], out: &mut Vec<Diagnostic>) {
    let b = &a.balloons[index];
    let remove = set(&b.id, "tail_to", Value::Null);
    let target = b.target();
    let Some(tip) = b.tip else {
        if let (Some(TailTo::Keepout(label)), Some(joint)) =
            (&source.tail_to, a.panel(&b.panel).and_then(|p| p.joint.as_ref()).filter(|j| j.continues))
        {
            let known: Vec<_> = joint.source.keepout.iter().map(|k| k.label.as_str()).collect();
            let known = if known.is_empty() { tr!("なし", "none").into() } else { known.join(", ") };
            out.push(
                Diagnostic::new(
                    Rule::TailTarget,
                    target,
                    trf!(
                        "tail_to で指定された「{label}」が向かいの{}ページの「{}」の keepout に見つからないため、しっぽを描画できません（使用可能: {known}）",
                        "Cannot draw tail: tail_to target \"{label}\" was not found in keepout on facing page {0}, panel \"{1}\" (available: {known})",
                        joint.page, joint.other
                    ),
                    tr!(
                        "向かいのコマの keepout の label か、[横, 縦] の座標を指定してください",
                        "Set tail_to to a keepout label on the facing panel, or to an [x, y] coordinate"
                    ),
                )
                .fix(remove),
            );
            return;
        }
        // 画像を読めないときは、そちらのエラーで知らせている
        if let (Some(TailTo::Keepout(label)), false) = (&source.tail_to, drawn) {
            out.push(
                Diagnostic::new(
                    Rule::TailTarget,
                    target,
                    trf!(
                        "コマに画像がないため、keepout「{label}」の位置を算出できず、しっぽを描画できません",
                        "Cannot draw tail: the panel has no image, so keepout \"{label}\" has no position"
                    ),
                    tr!(
                        "コマに image を設定するか、tail_to を [横, 縦] の座標で指定してください",
                        "Set image on the panel, or specify tail_to as an [x, y] coordinate"
                    ),
                )
                .fix(remove),
            );
        }
        return;
    };
    if b.shape() == Shape::None {
        out.push(
            Diagnostic::new(
                Rule::TailTarget,
                target,
                tr!(
                    "文字のみ（shape = \"none\"）のフキダシにはしっぽを描画できません",
                    "A text-only balloon (shape = \"none\") cannot have a tail"
                ),
                tr!("tail_to を削除するか、shape を変更してください", "Remove tail_to, or change shape"),
            )
            .fix(remove),
        );
        return;
    }
    if balloon::tail(b.form, b.center, b.radius, tip).is_none() {
        out.push(
            Diagnostic::new(
                Rule::TailTarget,
                target,
                tr!(
                    "しっぽの先端がフキダシの内側にあるため描画できません",
                    "Cannot draw tail because its tip is inside the balloon"
                ),
                if b.toward.is_some() {
                    tr!(
                        "at を動かしてフキダシを対象から離すか、tail_to を削除してください",
                        "Move the balloon away from the target with at, or remove tail_to"
                    )
                } else {
                    tr!(
                        "tail_to を話者の口元付近に移動するか、削除してください",
                        "Move tail_to near the speaker's mouth, or remove it"
                    )
                },
            )
            .fix(b.toward.and_then(|_| move_away(a, index, keepouts)))
            .fix(remove),
        );
        return;
    }
    let Some(base) = a.base(&b.panel) else { return };
    let on_page = (0.0..=a.size[0]).contains(&tip[0]) && (0.0..=a.size[1]).contains(&tip[1]);
    let on_figure =
        a.panel(&b.panel).and_then(|p| p.cutout.as_ref()).is_some_and(|c| c.covers(tip)) && b.clip.is_none();
    if on_page && (b.room.contains(tip) || on_figure) {
        return;
    }
    // フキダシの中心へ向けて戻し、コマに入った所を候補にする
    let clip = &base.clip;
    let inside = (1..100).map(|i| i as f32 / 100.0).find_map(|k| {
        let p = [0, 1].map(|i| tip[i] + (b.center[i] - tip[i]) * k);
        // 候補として書く桁数に丸めても、コマの中に残る点を選ぶ
        let p = base.frame.at(ratio(base, p).map(|v| round(v, 2) as f32));
        let ok = clip.contains(p) && (0.0..=a.size[0]).contains(&p[0]) && (0.0..=a.size[1]).contains(&p[1]);
        (ok && balloon::tail(b.form, b.center, b.radius, p).is_some()).then_some(p)
    });
    out.push(
        Diagnostic::new(
            Rule::TailTarget,
            target,
            if a.panel(&b.panel).is_some() {
                trf!("しっぽの先端がコマ「{}」の外に出ています", "Tail tip is outside panel \"{}\"", b.panel)
            } else {
                tr!("しっぽの先端がページの外に出ています", "Tail tip is outside the page").into()
            },
            tr!("tail_to を話者の口元付近に移動してください", "Move tail_to near the speaker's mouth"),
        )
        .fix(inside.map(|p| set(&b.id, "tail_to", pair(ratio(base, p))))),
    );
}

/// フキダシが隠す範囲。中心からの位置で表す
fn cover_shape(b: &PlacedBalloon) -> Vec<Polygon> {
    match balloon::body(b.form, [0.0, 0.0], b.radius) {
        Some(body) => vec![flatten(&body)],
        None => b.text.shapes(0.0),
    }
}

/// 隠れ具合を調べる点の、縦と横の数
const SAMPLES: usize = 12;

/// 四角の中に、まんべんなく置いた点
fn samples([l, t, r, b]: Rect) -> impl Iterator<Item = Point> {
    let step = |from: f32, to: f32, i: usize| from + (to - from) * (i as f32 + 0.5) / SAMPLES as f32;
    (0..SAMPLES * SAMPLES).map(move |i| [step(l, r, i % SAMPLES), step(t, b, i / SAMPLES)])
}

/// `rect` のうち、フキダシ `b` を `center` に置いたときに隠れる割合。`shape` は `cover_shape` の形
fn covered(b: &PlacedBalloon, shape: &[Polygon], center: Point, rect: Rect) -> f32 {
    let seen = |p: &Point| b.clip.as_ref().is_none_or(|c| c.contains(*p));
    let hides = |p: &Point| shape.iter().any(|s| s.contains([p[0] - center[0], p[1] - center[1]]));
    let hits = samples(rect).filter(|p| seen(p) && hides(p)).count();
    hits as f32 / (SAMPLES * SAMPLES) as f32
}

/// フキダシを `center` に置いたときのしっぽの先
fn tip_from(b: &PlacedBalloon, center: Point) -> Option<Point> {
    match b.toward {
        Some(to) => Some(balloon::tip_before(b.form, center, b.radius, to, &b.room)),
        None => b.tip,
    }
}

/// しっぽの形
fn tail_parts(b: &PlacedBalloon, center: Point, tip: Option<Point>) -> Vec<Polygon> {
    let tail = tip.and_then(|tip| balloon::tail(b.form, center, b.radius, tip)).unwrap_or_default();
    tail.iter().map(|p| b.shown(flatten(p))).collect()
}

/// しっぽが中央にかかる `keepout`。端に少しかかるのは、相手を指すために普通のこと
fn tail_hits<'a>(
    b: &PlacedBalloon,
    center: Point,
    tip: Option<Point>,
    keepouts: &'a [Keepout],
) -> Vec<&'a Keepout<'a>> {
    let parts = tail_parts(b, center, tip);
    keepouts
        .iter()
        .filter(|k| {
            let [l, t, r, b] = k.rect;
            let (dx, dy) = ((r - l) / 4.0, (b - t) / 4.0);
            let middle = Polygon(vec![[l + dx, t + dy], [r - dx, t + dy], [r - dx, b - dy], [l + dx, b - dy]]);
            parts.iter().any(|p| p.overlaps(&middle))
        })
        .collect()
}

fn covers(a: &Arrangement, index: usize, source: &Balloon, keepouts: &[Keepout], out: &mut Vec<Diagnostic>) {
    let b = &a.balloons[index];
    let shape = cover_shape(b);
    let mut fix = None;
    let mut hidden = Vec::new();
    for k in keepouts {
        let c = covered(b, &shape, b.center, k.rect);
        if c <= COVER {
            continue;
        }
        if hidden.is_empty() {
            fix = move_away(a, index, keepouts);
        }
        hidden.push((k.panel, k.label));
        out.push(
            Diagnostic::new(
                Rule::CoversKeepout,
                b.target(),
                trf!(
                    "コマ「{}」の保護領域 keepout「{}」を{:.0}%隠しています",
                    "Covers {2:.0}% of protected area (keepout) \"{1}\" in panel \"{0}\"",
                    k.panel,
                    k.label,
                    c * 100.0
                ),
                tr!(
                    "at を動かすか、font_scale や size で小さくしてください",
                    "Move it with at, or shrink it with font_scale or size"
                ),
            )
            .fix(fix.take()),
        );
    }

    let Some(tip) = b.tip else { return };
    for k in tail_hits(b, b.center, b.tip, keepouts) {
        if hidden.contains(&(k.panel, k.label)) {
            continue;
        }
        let [l, t, r, bottom] = k.rect;
        let own = k.panel == b.panel && (l..=r).contains(&tip[0]) && (t..=bottom).contains(&tip[1]);
        // 先が中に入り込んでいるなら、手前で止める。通り抜けているなら、フキダシのほうを動かす
        let stop = a.panel(&b.panel).filter(|_| own).and_then(|panel| {
            let to = Toward { rect: k.rect, gap: source.tail_gap };
            let before = balloon::tip_before(b.form, b.center, b.radius, to, &b.room);
            let clear = balloon::tail(b.form, b.center, b.radius, before).is_some()
                && tail_hits(b, b.center, Some(before), keepouts).is_empty();
            let named = keepouts.iter().filter(|o| (o.panel, o.label) == (k.panel, k.label)).count() == 1;
            let value = if named { json!(k.label) } else { pair(ratio(&panel.shape, before)) };
            clear.then(|| set(&b.id, "tail_to", value))
        });
        let already = matches!(&source.tail_to, Some(TailTo::Keepout(label)) if own && label == k.label);
        out.push(
            Diagnostic::new(
                Rule::CoversKeepout,
                b.target(),
                trf!(
                    "しっぽがコマ「{}」の保護領域 keepout「{}」の中央にかかっています",
                    "Tail crosses the center of protected area (keepout) \"{1}\" in panel \"{0}\"",
                    k.panel, k.label
                ),
                if own {
                    tr!(
                        "tail_to を手前で止めてください。tail_to に keepout の label を指定すると、手前で止まる位置が自動で決まります",
                        "Shorten tail_to so it stops before the target, or set tail_to to the keepout label to stop short automatically"
                    )
                } else {
                    tr!(
                        "at または tail_to を調整し、しっぽが横切らないようにしてください",
                        "Adjust at or tail_to so the tail does not cross it"
                    )
                },
            )
            .fix(if own && !already { stop } else { move_clear(a, index, keepouts, 0, crossed(a, index, b, b.center, b.tip).len()) }),
        );
    }
}

/// 重なりを調べるための、フキダシの形と文字の範囲
struct Solid {
    body: Option<Polygon>,
    lines: Vec<Polygon>,
}

impl Solid {
    fn new(b: &PlacedBalloon, center: Point) -> Self {
        /// 線の太さのぶん、触れて見える幅（mm）
        const TOUCH: f32 = 0.25;
        /// 文字の枠と字面の差（mm）
        const INSET: f32 = 0.5;
        let [x, y] = center;
        let moved = |shape: Polygon| b.shown(Polygon(shape.0.iter().map(|p| [p[0] + x, p[1] + y]).collect()));
        Self {
            body: balloon::body(b.form, center, b.radius.map(|r| r + TOUCH)).map(|p| b.shown(flatten(&p))),
            lines: b.text.shapes(INSET).into_iter().map(moved).collect(),
        }
    }

    /// 上に描く `later` と重なって、読みにくくなるか
    fn clashes(&self, later: &Self) -> bool {
        match (&self.body, &later.body) {
            (Some(a), Some(b)) => a.overlaps(b),
            (None, Some(b)) => self.lines.iter().any(|l| l.overlaps(b)),
            // 描き文字がフキダシの余白にかかるだけなら読める
            (_, None) => self.mixes(later),
        }
    }

    /// 文字どうしが重なるか。つないだフキダシは形が1つになるので、これだけを調べる
    fn mixes(&self, other: &Self) -> bool {
        self.lines.iter().any(|a| other.lines.iter().any(|b| a.overlaps(b)))
    }
}

/// 上に描く形が、下のフキダシの文字を隠すか。描き文字は、わざと一部を隠すことが多いので数えない
fn hides(over: &[Polygon], under: &Solid) -> bool {
    under.body.is_some() && under.lines.iter().any(|l| over.iter().any(|o| o.overlaps(l)))
}

/// しっぽが通る所。考えごとの泡は、泡と泡の間もつなげて考える
fn tail_way(b: &PlacedBalloon, center: Point, tip: Option<Point>) -> Vec<Polygon> {
    /// 泡をつなぐ帯の、幅の半分（mm）
    const HALF: f32 = 0.5;
    let mut parts = tail_parts(b, center, tip);
    if let (Shape::Cloud, false, Some(tip)) = (b.shape(), parts.is_empty(), tip) {
        let d = [tip[0] - center[0], tip[1] - center[1]];
        let k = HALF / d[0].hypot(d[1]);
        let [nx, ny] = [-d[1] * k, d[0] * k];
        let side = |p: Point, s: f32| [p[0] + nx * s, p[1] + ny * s];
        parts.push(Polygon(vec![side(center, 1.0), side(tip, 1.0), side(tip, -1.0), side(center, -1.0)]));
    }
    parts
}

/// 上に描くしっぽが下のフキダシを隠すか、上のフキダシがしっぽを途中で切るか
fn cut(a: &Arrangement, (i, tail): (usize, &[Polygon]), (j, other): (usize, &Solid)) -> bool {
    let hits = |shape: &Polygon| tail.iter().any(|t| t.overlaps(shape));
    match &other.body {
        Some(body) => hits(body),
        // しっぽの上に描く文字は、そのまま読める
        None => i > j && a.balloons[j].shape() == Shape::None && other.lines.iter().any(hits),
    }
}

/// `index` 番目のフキダシ `b` を `center` に置いたとき、しっぽとフキダシが交わる相手。自分のしっぽも、相手のしっぽも数える
fn crossed(a: &Arrangement, index: usize, b: &PlacedBalloon, center: Point, tip: Option<Point>) -> Vec<usize> {
    let (own, solid) = (tail_way(b, center, tip), Solid::new(b, center));
    let joined = a.joined(index);
    let others = a.balloons.iter().enumerate().filter(|(j, _)| !joined.contains(j));
    others
        .filter(|(j, o)| {
            cut(a, (index, &own), (*j, &Solid::new(o, o.center)))
                || cut(a, (*j, &tail_way(o, o.center, o.tip)), (index, &solid))
        })
        .map(|(j, _)| j)
        .collect()
}

fn crossing(a: &Arrangement, index: usize, keepouts: &[Keepout], out: &mut Vec<Diagnostic>) {
    let b = &a.balloons[index];
    let (own, solid) = (tail_way(b, b.center, b.tip), Solid::new(b, b.center));
    let parts = tail_parts(b, b.center, b.tip);
    let hidden = |j: usize, other: &Solid| j < index && hides(&parts, other);
    let joined = a.joined(index);
    let mut across = a.balloons.iter().enumerate().filter(|(j, o)| {
        let other = Solid::new(o, o.center);
        // フキダシどうしが重なっているなら、そちらの注意で直せる
        let apart = if *j < index { !other.clashes(&solid) } else { !solid.clashes(&other) };
        !joined.contains(j) && apart && cut(a, (index, &own), (*j, &other))
    });
    // 文字を隠している相手がいれば、先に知らせる
    let Some(first) = across.next() else { return };
    let unreadable = |(j, o): &(usize, &PlacedBalloon)| hidden(*j, &Solid::new(o, o.center));
    let (j, other) = std::iter::once(first).chain(across).find(unreadable).unwrap_or(first);
    let (rule, message) = if unreadable(&(j, other)) {
        (Rule::TextHidden, trf!("しっぽが「{}」の文字を隠しています", "Tail covers text in \"{}\"", other.target()))
    } else {
        (Rule::TailCrossesBalloon, trf!("しっぽが「{}」にかかっています", "Tail crosses \"{}\"", other.target()))
    };
    let hits = |i: usize| {
        let b = &a.balloons[i];
        tail_hits(b, b.center, b.tip, keepouts).len()
    };
    out.push(
        Diagnostic::new(
            rule,
            b.target(),
            message,
            tr!(
                "どちらかの at を動かすか、tail_to の向きを変えて、しっぽが横切らないようにしてください",
                "Move either balloon with at, or adjust tail_to so the tail does not cross it"
            ),
        )
        .fix(move_clear(a, index, keepouts, hits(index), 0))
        .fix(move_clear(a, j, keepouts, hits(j), 0)),
    );
}

fn overlap(a: &Arrangement, index: usize, keepouts: &[Keepout], out: &mut Vec<Diagnostic>) {
    let b = &a.balloons[index];
    let solid = Solid::new(b, b.center);
    let joined = a.joined(index);
    if let Some(j) =
        joined.iter().find(|j| **j < index && solid.mixes(&Solid::new(&a.balloons[**j], a.balloons[**j].center)))
    {
        out.push(
            Diagnostic::new(
                Rule::BalloonOverlap,
                b.target(),
                trf!(
                    "連結先の「{}」と文字が重なっています",
                    "Text overlaps with connected balloon \"{}\"",
                    a.balloons[*j].target()
                ),
                tr!(
                    "どちらかの at を動かして文字が重ならないようにしてください。フキダシ本体どうしは重なって問題ありません",
                    "Move either balloon with at so the text does not overlap (the balloon outlines may overlap)"
                ),
            )
            .fix(move_away(a, index, keepouts)),
        );
        return;
    }
    let others = || a.balloons[..index].iter().enumerate().filter(|(j, _)| !joined.contains(j));
    let unders = || others().map(|(_, o)| (o, Solid::new(o, o.center)));
    if let Some((under, _)) = unders().find(|(_, o)| hides(solid.body.as_slice(), o)) {
        out.push(
            Diagnostic::new(
                Rule::TextHidden,
                b.target(),
                trf!("「{}」の文字を隠しています", "Covers text in \"{}\"", under.target()),
                tr!(
                    "どちらかの at を動かすか、改行、font_scale、size で小さくしてください",
                    "Move either balloon with at, or shrink one with line breaks, font_scale, or size"
                ),
            )
            .fix(move_away(a, index, keepouts)),
        );
        return;
    }
    let Some((under, _)) = unders().find(|(_, o)| o.clashes(&solid)) else { return };
    out.push(
        Diagnostic::new(
            Rule::BalloonOverlap,
            b.target(),
            trf!("「{}」と重なっています", "Overlaps \"{}\"", under.target()),
            tr!(
                "どちらかの at を動かすか、font_scale や size で小さくしてください。意図的に重ねる場合はそのままで問題ありません",
                "Move either balloon with at, or shrink one with font_scale or size. Safe to ignore if the overlap is intentional"
            ),
        )
        .fix(move_away(a, index, keepouts)),
    );
}

/// つないだ所の帯が、顔や別のフキダシにかかっていないか
fn neck(a: &Arrangement, index: usize, keepouts: &[Keepout], out: &mut Vec<Diagnostic>) {
    let b = &a.balloons[index];
    let (Some(neck), Some(to)) = (a.neck(b, 0.0).map(|n| b.shown(flatten(&n))), &b.connect_to) else { return };
    let joined = a.joined(index);
    // 本体に隠れる所は、それぞれの注意で知らせている
    let bodies: Vec<_> =
        joined.iter().filter_map(|i| Solid::new(&a.balloons[*i], a.balloons[*i].center).body).collect();
    let seen = |p: Point| neck.contains(p) && !bodies.iter().any(|b| b.contains(p));
    let shown = |rect: Rect| samples(rect).filter(|p| seen(*p)).count() as f32 / (SAMPLES * SAMPLES) as f32;
    let face = keepouts.iter().find(|k| shown(k.rect) > COVER);
    let others = a.balloons.iter().enumerate().filter(|(j, _)| !joined.contains(j));
    let crossed = others.map(|(_, o)| (o, Solid::new(o, o.center))).find(|(_, o)| match &o.body {
        Some(body) => body.overlaps(&neck),
        None => o.lines.iter().any(|l| l.overlaps(&neck)),
    });
    let (rule, what) = match (face, crossed) {
        (Some(k), _) => (
            Rule::CoversKeepout,
            trf!(
                "コマ「{}」の保護領域 keepout「{}」を隠しています",
                "covers protected area (keepout) \"{1}\" in panel \"{0}\"",
                k.panel,
                k.label
            ),
        ),
        (None, Some((o, _))) => {
            (Rule::TailCrossesBalloon, trf!("「{}」に重なっています", "overlaps \"{}\"", o.target()))
        }
        (None, None) => return,
    };
    out.push(
        Diagnostic::new(
            rule,
            b.target(),
            trf!("「{to}」との連結部分が{what}", "Connection to \"{to}\" {what}"),
            tr!(
                "2つの at を近づけるか、間にある要素を移動してください。連結を解除する場合は connect_to を削除します",
                "Move the balloons closer together with at, or move what lies between them. Remove connect_to to disconnect them"
            ),
        )
        .fix(set(&b.id, "connect_to", Value::Null)),
    );
}

/// ページ番号にかかるか。番号は一番上に描く
fn on_number(solid: &Solid, number: &Polygon) -> bool {
    solid.body.iter().chain(&solid.lines).any(|s| s.overlaps(number))
}

fn over_number(a: &Arrangement, index: usize, keepouts: &[Keepout], out: &mut Vec<Diagnostic>) {
    let (b, Some(number)) = (&a.balloons[index], &a.number) else { return };
    if !on_number(&Solid::new(b, b.center), &number.area()) {
        return;
    }
    out.push(
        Diagnostic::new(
            Rule::BalloonOverlap,
            b.target(),
            tr!("ページ番号と重なっています", "Overlaps the page number"),
            tr!(
                "at を動かすか、[layout] に page_number = false と書いて、このページの番号を消してください",
                "Move it with at, or set page_number = false in [layout] to hide the page number on this page"
            ),
        )
        .fix(move_away(a, index, keepouts)),
    );
}

/// フキダシを、近くの空いた所へ動かす編集命令
fn move_away(a: &Arrangement, index: usize, keepouts: &[Keepout]) -> Option<Edit> {
    let b = &a.balloons[index];
    // しっぽが原因の重なりは、動かしても残る。別の注意で直せるので、増えなければよい
    let (hits, crossing) = (tail_hits(b, b.center, b.tip, keepouts).len(), crossed(a, index, b, b.center, b.tip).len());
    move_clear(a, index, keepouts, hits, crossing)
}

/// しっぽが中央にかかる `keepout` を `hits` 個以下に、しっぽと交わるフキダシを `crossing` 個以下にする置き場所を探す
fn move_clear(a: &Arrangement, index: usize, keepouts: &[Keepout], hits: usize, crossing: usize) -> Option<Edit> {
    let b = &a.balloons[index];
    let base = a.base(&b.panel)?;
    free_place(a, index, b, base, keepouts, [hits, crossing]).map(|place| set(&b.id, "at", place))
}

/// `index` 番目のフキダシ `b` を置ける、一番近い場所。`at` の値で返す。
/// 見せたい範囲にまったくかからない場所を選び、遠すぎるときやないときは、注意が消えるだけの、少しかかる場所にする
fn free_place(
    a: &Arrangement,
    index: usize,
    b: &PlacedBalloon,
    base: &PanelShape,
    keepouts: &[Keepout],
    [hits, crossing]: [usize; 2],
) -> Option<Value> {
    let shape = cover_shape(b);
    let [l, t, r, bottom] = base.frame.bounds();
    // 枠で切る形は、紙の外にかかっても見えない
    let [rx, ry] = if b.clip.is_some() { [b.text.width / 2.0, b.text.height / 2.0] } else { b.radius };
    let others: Vec<_> = a.balloons.iter().map(|o| Solid::new(o, o.center)).collect();
    let joined = a.joined(index);
    // 文字を、この中に収める
    let inside = b.clip.as_ref().or((b.shape() == Shape::None).then_some(&base.clip));
    let clear = |p: Point| {
        let tip = tip_from(b, p);
        let solid = Solid::new(b, p);
        shortage(a, [p[0] - rx, p[1] - ry, p[0] + rx, p[1] + ry]) <= 0.0
            && (l..=r).contains(&p[0])
            && (t..=bottom).contains(&p[1])
            && inside.is_none_or(|clip| outside(b, p, clip) == 0.0)
            && keepouts.iter().all(|k| covered(b, &shape, p, k.rect) < COVER / 2.0)
            && tip.is_none_or(|tip| balloon::tail(b.form, p, b.radius, tip).is_some())
            && tail_hits(b, p, tip, keepouts).len() <= hits
            && others.iter().enumerate().all(|(i, o)| match i.cmp(&index) {
                _ if i != index && joined.contains(&i) => !o.mixes(&solid),
                std::cmp::Ordering::Less => !o.clashes(&solid),
                std::cmp::Ordering::Equal => true,
                std::cmp::Ordering::Greater => !solid.clashes(o),
            })
            && crossed(a, index, b, p, tip).len() <= crossing
            && !a.number.as_ref().is_some_and(|n| on_number(&solid, &n.area()))
    };
    // 点で調べる `covered` は、点の間に入る細いトゲを見落とす。ここでは形どうしで確かめる
    let apart = |p: Point| {
        let moved = shape.iter().map(|s| b.shown(Polygon(s.0.iter().map(|q| [q[0] + p[0], q[1] + p[1]]).collect())));
        let moved: Vec<_> = moved.collect();
        keepouts.iter().all(|k| {
            let [l, t, r, b] = k.rect;
            let area = Polygon(vec![[l, t], [r, t], [r, b], [l, b]]);
            !moved.iter().any(|s| s.overlaps(&area))
        })
    };
    let places = (1..=60).flat_map(|ring| {
        let d = ring as f32 * 2.0;
        (0..24).map(move |i| (d, i as f32 / 24.0 * std::f32::consts::TAU))
    });
    let mut near = None;
    for (d, angle) in places {
        if near.is_some_and(|(nearest, _)| d > nearest + FARTHER) {
            break;
        }
        // 原稿に書く桁数に丸めた位置で確かめる
        let at = ratio(base, [b.center[0] + d * angle.cos(), b.center[1] + d * angle.sin()]);
        let at = at.map(|v| round(v, 2) as f32);
        let p = base.frame.at(at);
        if !clear(p) {
            continue;
        }
        if apart(p) {
            return Some(pair(at));
        }
        near.get_or_insert((d, at));
    }
    near.map(|(_, at)| pair(at))
}

fn many_panels(page: &Page, out: &mut Vec<Diagnostic>) {
    let count = page.panels.len();
    if count > MANY {
        out.push(Diagnostic::new(
            Rule::ManyPanels,
            "page",
            trf!(
                "コマ数が{count}個あり、1コマあたりが小さく読みにくくなります（目安は{MANY}個以下）",
                "Page has {count} panels, making each panel small and hard to read ({MANY} or fewer recommended)"
            ),
            tr!(
                "コマ数を減らすか、次のページに分割してください。意図的に細かく割っている場合はそのままで問題ありません",
                "Reduce the panel count, or move some panels to the next page. Safe to ignore if small panels are intentional"
            ),
        ));
    }
}

/// 段の間より広い、横のコマの間。どこかと、段の間、コマの間（mm）
fn wide_gap(page: &Page, setup: &PageSetup) -> Option<(Place, [f32; 2])> {
    let borders = borders(page, setup);
    let rows = borders.iter().filter(|b| b.place.between.is_none());
    // 空白のない段は、わざとくっつけている
    rows.filter(|b| b.gap > 0.0).find_map(|row| {
        let beside = borders.iter().filter(|b| {
            let (at, row) = (&b.place, &row.place);
            at.between.is_some() && at.path == row.path && (at.row == row.row || at.row == row.row + 1)
        });
        let wide = beside.filter(|b| b.gap > row.gap + TOLERANCE).max_by(|a, b| a.gap.total_cmp(&b.gap))?;
        Some((wide.place.clone(), [row.gap, wide.gap]))
    })
}

/// 横のコマの間が段の間より広いと、先に下のコマへ目が進む
fn gap_order(page: &Page, setup: &PageSetup, out: &mut Vec<Diagnostic>) {
    let Some((place, [rows, panels])) = wide_gap(page, setup) else { return };
    let row = match place.path.as_slice() {
        [] => trf!("{}段目", "row {}", place.row + 1),
        path => {
            let ids = page.layout.rows_at(path).and_then(|r| r.get(place.row)).map(Row::ids).unwrap_or_default();
            trf!("「{}」の並び", "the row containing \"{}\"", ids.join(tr!("、", ", ")))
        }
    };
    // 段ごとに決めていない空白なら、入れ替えれば直る
    let now = page.layout.gutter(setup);
    let mut swapped = page.clone();
    swapped.layout.gutter = PageGutter { rows: Some(now.panels), panels: Some(now.rows) };
    let fix = (now.panels > now.rows && wide_gap(&swapped, setup).is_none())
        .then(|| set("layout", "gutter", json!({ "rows": round(now.panels, 2), "panels": round(now.rows, 2) })));
    out.push(
        Diagnostic::new(
            Rule::GapOrder,
            "layout",
            trf!(
                "{row}では横のコマ間隔（{panels}mm）が段の間隔（{rows}mm）より広く、隣より先に下のコマへ視線が移るおそれがあります",
                "In {row}, the panel gutter ({panels} mm) is wider than the row gutter ({rows} mm), which can lead the reader's eye downward before across"
            ),
            tr!(
                "gutter の rows や gap_below を広げるか、panels や gap_between を狭めてください。意図的に間を空けている場合はそのままで問題ありません",
                "Increase gutter.rows or gap_below, or decrease gutter.panels or gap_between. Safe to ignore if the spacing is intentional"
            ),
        )
        .fix(fix),
    );
}

/// 見開きの谷間にかかる顔など。本では、綴じ目に入って見えにくい
fn on_fold(a: &Arrangement, out: &mut Vec<Diagnostic>) {
    /// 谷間から、これより近ければ知らせる（mm）
    const NEAR: f32 = 5.0;
    for p in &a.panels {
        let Some(joint) = p.joint.as_ref().filter(|j| !j.continues) else { continue };
        let fold = joint.fold(a.size[0]);
        for (label, [l, _, r, _]) in &p.keepout[..p.behind] {
            if l - NEAR < fold && fold < r + NEAR {
                out.push(Diagnostic::new(
                    Rule::KeepoutFold,
                    &p.id,
                    trf!(
                        "保護領域 keepout「{label}」が見開きののど付近にかかっています。製本時に綴じ目に入って見えにくくなります",
                        "Protected area (keepout) \"{label}\" is near the spread spine and may disappear into the binding fold"
                    ),
                    tr!(
                        "focus を左右に動かすか zoom を調整し、のどから5mm以上離してください。電子表示のみの場合はそのままで問題ありません",
                        "Shift focus horizontally or adjust zoom to keep it at least 5 mm from the spine. Safe to ignore for screen-only viewing"
                    ),
                ));
            }
        }
    }
}

fn bleed_binding(page: &Page, setup: &PageSetup, a: &Arrangement, out: &mut Vec<Diagnostic>) {
    let Some(edge) = binding(setup, page.number) else { return };
    for p in &page.panels {
        // 見開きの絵は、谷間までつなげる
        let placed = a.panel(&p.id).filter(|p| p.joint.is_none());
        let Some([l, _, r, _]) = placed.map(|p| p.shape.clip.bounds()) else { continue };
        let past = if edge == Edge::Left { l < -TOLERANCE } else { r > a.size[0] + TOLERANCE };
        if !past {
            continue;
        }
        let kept: Vec<_> = p.bleed.iter().filter(|e| **e != edge).map(|e| e.name()).collect();
        let fix = p.bleed.contains(&edge).then(|| {
            let kept = if kept.is_empty() { Value::Null } else { json!(kept) };
            set(&p.id, "bleed", kept)
        });
        let side = if edge == Edge::Left { tr!("左", "left") } else { tr!("右", "right") };
        out.push(
            Diagnostic::new(
                Rule::BleedBinding,
                &p.id,
                trf!(
                    "{side}辺はのど（綴じ側）のため、断ち切りにした絵が綴じ目に隠れて見えにくくなります",
                    "The {side} edge is on the spine side, so bleeding art there may disappear into the binding fold"
                ),
                if fix.is_some() {
                    tr!(
                        "bleed からこの辺を外してください。1枚の絵を見開き2ページにまたがらせる場合は、bleed ではなく向かいのページのコマに continues を指定します",
                        "Remove this edge from bleed. To span one image across a spread, use continues on the facing panel instead of bleed"
                    )
                } else {
                    tr!(
                        "polygon の頂点を余白の内側に移動してください。意図的に広げている場合はそのままで問題ありません",
                        "Move the polygon vertices inside the margins. Safe to ignore if extending to the spine is intentional"
                    )
                },
            )
            .fix(fix),
        );
    }
}

/// 余白にはみ出したセリフ。紙の端に近すぎるものは、エラーで知らせている
fn in_margin(a: &Arrangement, b: &PlacedBalloon, setup: &PageSetup, out: &mut Vec<Diagnostic>) {
    if b.shape() == Shape::None || a.panel(&b.panel).is_none() || shortage(a, b.text_rect()) > 0.0 {
        return;
    }
    let (m, [w, h]) = (setup.margin, a.size);
    let room = [m.left, m.top, w - m.right, h - m.bottom];
    let [l, t, r, bottom] = b.text_rect();
    let over = [room[0] - l, room[1] - t, r - room[2], bottom - room[3]].into_iter().fold(f32::MIN, f32::max);
    if over <= TOLERANCE {
        return;
    }
    out.push(
        Diagnostic::new(
            Rule::TextInMargin,
            b.target(),
            trf!(
                "セリフが余白に{over:.1}mmはみ出しています。印刷や製本のずれで端に寄りすぎたり切れたりするおそれがあります",
                "Text extends {over:.1} mm into the margin and may sit too close to the edge or get cut off during printing and binding"
            ),
            tr!(
                "断ち切りのコマであっても、セリフは余白の内側に配置するのが安全です。at を内側に動かしてください",
                "Even in a bleeding panel, keep dialogue inside the margins. Move it inward with at"
            ),
        )
        .fix(moved_into(a, b, room, [b.text.width / 2.0, b.text.height / 2.0])),
    );
}

/// 本のページは、紙を折って作るので、4か8の倍数になる
fn page_count(project: &Project, page: &Page, out: &mut Vec<Diagnostic>) {
    const SHEET: usize = 4;
    let Ok(pages) = project.page_numbers() else { return };
    if page.number == 0 || pages.last() != Some(&page.number) || pages.len() % SHEET == 0 {
        return;
    }
    let (count, next) = (pages.len(), pages.len().next_multiple_of(SHEET));
    out.push(Diagnostic::new(
        Rule::PageCount,
        "page",
        trf!(
            "合計{count}ページです。多くの印刷所では本文ページ数を4または8の倍数にする必要があります",
            "Total page count is {count}. Most print shops require the interior page count to be a multiple of 4 or 8"
        ),
        trf!(
            "あと{}ページ追加して{next}ページにするか、印刷所の規定を確認してください。表紙を別途作成する場合は表紙を除いて数えます",
            "Add {} more to reach {next} pages, or check your print shop's requirements (exclude the cover if printed separately)",
            next - count
        ),
    ));
}

/// `later` が `earlier` より先に読まれる位置にあるか。どちらも、中心と、大きさの半分
pub(crate) fn read_before(later: (Point, Point), earlier: (Point, Point), rtl: bool) -> bool {
    // 大きさに対する、読み進む向きと下向きのずれ
    let gap = |k: usize| (later.0[k] - earlier.0[k]) / (later.1[k] + earlier.1[k]);
    let (ahead, down) = (if rtl { -gap(0) } else { gap(0) }, gap(1));
    (ahead <= -0.5 && down < 0.5) || (down <= -0.5 && ahead < 0.5)
}

/// 同じコマのフキダシが、書いた順に読まれる位置にあるか
fn order(a: &Arrangement, direction: Direction, out: &mut Vec<Diagnostic>) {
    // 文字だけのものは描き文字のことが多く、読む順に縛られない
    let read: Vec<_> = a.balloons.iter().filter(|b| b.shape() != Shape::None).collect();
    for (i, later) in read.iter().enumerate() {
        let before = read[..i].iter().find(|earlier| {
            if earlier.panel != later.panel {
                return false;
            }
            let [e, l] = [earlier, later].map(|b| (b.center, b.radius));
            read_before(l, e, direction == Direction::Rtl)
        });
        if let Some(earlier) = before {
            // 話す人の並びが逆なら、フキダシだけを動かすとしっぽが交わる
            let facing = |b: &PlacedBalloon| b.toward.map(|to| (to.rect[0] + to.rect[2]) / 2.0);
            let swapped = match (facing(earlier), facing(later)) {
                (Some(e), Some(l)) if direction == Direction::Rtl => e < l,
                (Some(e), Some(l)) => e > l,
                _ => false,
            };
            out.push(
                Diagnostic::new(
                    Rule::ReadingOrder,
                    later.target(),
                    trf!(
                        "原稿上は「{}」より後ですが、先に読まれる位置に配置されています",
                        "Follows \"{}\" in the manuscript, but is positioned to be read before it",
                        earlier.id
                    ),
                    trf!(
                        "先に読ませたい場合は原稿の順序を入れ替え、そうでなければ「{}」より{}か下に移動してください{}",
                        "Reorder it in the manuscript if it should be read first; otherwise move it below or to the {1} of \"{0}\"{2}",
                        earlier.id,
                        if direction == Direction::Rtl { tr!("左", "left") } else { tr!("右", "right") },
                        if swapped {
                            tr!(
                                "。先に話す人物が絵の中で後に読む側に配置されています。コマに flip = true を指定して画像を左右反転し、\
                             フキダシの左右も入れ替える方法もあります",
                                ". The first speaker appears on the side read later; you can also set flip = true on the panel to mirror the artwork and swap the balloon sides"
                            )
                        } else {
                            ""
                        }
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
