//! 必要な絵の一覧を、作画担当にそのまま渡せるMarkdownにする。

use komagumi_core::art::{Art, Arts, Covered, NoteKind, Picture, State, ratio};
use komagumi_core::{tr, trf};

/// 一覧に出す順。用意が要るものを先にする
const TODO: [State; 3] = [State::Waiting, State::Missing, State::LowResolution];

/// `title` は作品名
pub fn markdown(title: &str, arts: &Arts) -> String {
    let count = |state| arts.arts.iter().filter(|a| a.state == state).count();
    let counts: Vec<_> = State::ALL
        .into_iter()
        .filter(|s| count(*s) > 0)
        .map(|s| trf!("{}{}枚", "{}: {}", s.label(), count(s)))
        .collect();
    let mut out = vec![trf!("# 必要な絵の一覧：{title}", "# Artwork list: {title}"), String::new()];
    out.push(if counts.is_empty() {
        tr!("コマはありません", "No panels").into()
    } else {
        counts.join(tr!("、", ", "))
    });
    let noted = |kind| arts.arts.iter().filter(|a| a.notes.iter().any(|n| n.kind == kind)).count();
    let noted: Vec<_> = [
        (NoteKind::ShapeMismatch, tr!("縦横比がコマと大きく違う絵", "Aspect ratio far from the panel's")),
        (NoteKind::BelowColorDpi, tr!("カラー印刷の目安350dpiに足りない絵", "Below 350 dpi for color printing")),
    ]
    .into_iter()
    .filter(|(kind, _)| noted(*kind) > 0)
    .map(|(kind, name)| trf!("{name}{}枚", "{name}: {}", noted(kind)))
    .collect();
    if !noted.is_empty() {
        out.extend([
            String::new(),
            trf!("確かめたほうがよい絵：{}", "Worth checking: {}", noted.join(tr!("、", ", "))),
        ]);
    }
    let todo = |a: &&Art| TODO.contains(&a.state);
    if arts.arts.iter().any(|a| todo(&a)) {
        out.extend([
            String::new(),
            tr!(
                "絵は書いてある縦横比で、端まで描いてください。位置の%は、絵の左上を0%、右下を100%とした場所です。飛び出し画像（コマの枠より手前に重ねる絵）は、この一覧には入っていません。",
                "Draw each picture at the given aspect ratio, all the way to its edges. Positions in % run from the top-left (0%) to the bottom-right (100%) of the picture. Breakout images (art layered in front of the panel frame) are not listed."
            )
            .into(),
            String::new(),
            tr!(
                "おすすめの大きさは、あとでコマを少し直しても足りるように、最低限の大きさより1割大きくしてあります。顔や指先など、切れると困るものは、絵の端や切れて見えなくなる所から、絵の幅や高さの5%ほど離してください。",
                "The suggested size is 10% larger than the minimum, so the picture still works if the panel later changes slightly. Keep anything that must not be cut off, such as faces and fingertips, about 5% of the picture's width or height away from the edges and any area that will be cut off."
            )
            .into(),
        ]);
    }
    for a in arts.arts.iter().filter(todo) {
        out.extend([String::new(), format!("## {}", heading(a)), String::new()]);
        out.extend(details(a).into_iter().map(|line| format!("- {line}")));
    }
    for (state, name) in [
        (State::Ready, tr!("そろっている絵", "Ready")),
        (State::Unwritten, tr!("描く内容も画像もないコマ", "Panels with no description and no image")),
    ] {
        let all: Vec<_> = arts.arts.iter().filter(|a| a.state == state).collect();
        if all.is_empty() {
            continue;
        }
        out.extend([String::new(), format!("## {name}"), String::new()]);
        if state == State::Unwritten {
            out.extend([
                tr!(
                    "わざと空けたコマなら、そのままで構いません。",
                    "Leave these as they are if they are blank on purpose."
                )
                .into(),
                String::new(),
            ]);
        }
        for a in all {
            let Some(image) = &a.image else {
                out.push(format!("- {}", place(a)));
                continue;
            };
            out.push(trf!("- {}：{}", "- {}: {}", place(a), file(image)));
            out.extend(shown(image).into_iter().chain(notes(a)).map(|line| format!("  - {line}")));
        }
    }
    if !arts.problems.is_empty() {
        out.extend([String::new(), tr!("## 一覧にできなかった所", "## Could not be listed").into(), String::new()]);
        out.extend(
            arts.problems
                .iter()
                .map(|p| trf!("- {}ページ {}", "- Page {}, {}", p.page, one_line(&p.diagnostic.to_string()))),
        );
    }
    out.push(String::new());
    out.join("\n")
}

/// ページとコマ。見開きなら両方
fn place(a: &Art) -> String {
    match &a.joined {
        Some(j) => {
            let (mut all, name) = (
                vec![(a.page, &a.panel), (j.page, &j.panel)],
                tr!("（見開きで1枚）", " (one picture across the spread)"),
            );
            all.sort();
            let [first, second] = [0, 1].map(|i| trf!("{}ページ {}", "Page {}, {}", all[i].0, all[i].1));
            format!("{first}{}{second}{name}", tr!("＋", " + "))
        }
        None => trf!("{}ページ {}", "Page {}, {}", a.page, a.panel),
    }
}

fn heading(a: &Art) -> String {
    trf!("{}：{}", "{}: {}", place(a), a.state.label())
}

fn details(a: &Art) -> Vec<String> {
    let mut out = vec![];
    let none = || tr!("（未記入）", "(not described)").into();
    out.push(trf!("描く内容：{}", "What to draw: {}", a.art.as_deref().map_or_else(none, one_line)));
    if !a.lines.is_empty() {
        let lines: Vec<_> = a.lines.iter().map(|l| trf!("「{}」", "\"{}\"", one_line(&l.text))).collect();
        out.push(trf!("セリフ：{}", "Dialogue: {}", lines.join(tr!("", " "))));
    }
    if let Some(image) = &a.image {
        out.push(trf!("画像ファイル：{}", "Image file: {}", file(image)));
        out.extend(shown(image));
        out.extend(notes(a));
    }
    let [w, h] = a.size_mm;
    let way = match a.aspect {
        v if v > 1.05 => tr!("横長", "landscape"),
        v if v < 0.95 => tr!("縦長", "portrait"),
        _ => tr!("ほぼ正方形", "roughly square"),
    };
    let ratio = ratio(a.aspect as f32);
    out.push(trf!(
        "縦横比：{way}（横:縦 = {ratio}）、仕上がりで{w}×{h}mm",
        "Aspect ratio: {way} (width:height = {ratio}), {w} x {h} mm in print"
    ));
    let ([cw, ch], [mw, mh]) = (a.pixels.color_suggested, a.pixels.mono_suggested);
    out.push(trf!(
        "おすすめの大きさ：カラー {cw}×{ch}px、モノクロ線画 {mw}×{mh}px",
        "Suggested size: color {cw} x {ch} px, black-and-white line art {mw} x {mh} px"
    ));
    let ([cw, ch], [mw, mh]) = (a.pixels.color_350dpi, a.pixels.mono_600dpi);
    out.push(trf!(
        "最低限の大きさ：カラー {cw}×{ch}px（350dpi）、モノクロ線画 {mw}×{mh}px（600dpi）",
        "Minimum size: color {cw} x {ch} px (350 dpi), black-and-white line art {mw} x {mh} px (600 dpi)"
    ));
    if !a.balloons.is_empty() {
        let all: Vec<_> = a.balloons.iter().map(|Covered { rect, .. }| area(*rect)).collect();
        out.push(trf!(
            "フキダシが重なる所（顔や手を置かない）：{}",
            "Covered by balloons (keep faces and hands out): {}",
            all.join(tr!("、", "; "))
        ));
    }
    if let Some(visible) = a.visible {
        out.push(trf!(
            "仕上がりで見える範囲：{}。この外は切れて見えません",
            "Visible after trimming: {}. Anything outside is cut off",
            span(visible)
        ));
    }
    if !a.shape.is_empty() {
        let points: Vec<_> = a.shape.iter().map(|[x, y]| format!("({}%, {}%)", percent(*x), percent(*y))).collect();
        out.push(trf!(
            "四角でないコマなので、次の点を結んだ形の外は切れて見えません（横, 縦）：{}",
            "The panel is not rectangular; anything outside this outline is cut off (across, down): {}",
            points.join(" ")
        ));
    }
    if let Some(fold) = a.fold {
        out.push(trf!(
            "横{}%の所が本の綴じ目になるので、顔や手を置かないでください",
            "The book's spine falls at {}% across; keep faces and hands away from it",
            percent(fold)
        ));
    }
    if a.cutout {
        out.push(
            tr!("このコマには、別に飛び出し画像があります", "This panel also has a separate breakout image").into(),
        );
    }
    out
}

/// 画像のファイルと、読めれば今の大きさ
fn file(image: &Picture) -> String {
    let now = image.size.zip(image.dpi).zip(image.aspect).map(|(([w, h], dpi), aspect)| {
        let ratio = ratio(aspect as f32);
        trf!(
            "（今は{w}×{h}px、横:縦 = {ratio}、仕上がりで約{dpi}dpi）",
            " (currently {w} x {h} px, width:height = {ratio}, about {dpi} dpi at print size)"
        )
    });
    image.path.clone() + &now.unwrap_or_default()
}

/// 今の絵の見えている範囲。ほとんど切れていなければ書かない
fn shown(image: &Picture) -> Option<String> {
    let part = image.shown.filter(|[_, _, w, h]| w.min(*h) < 0.95)?;
    Some(trf!("今の絵で見えている範囲：{}", "Part of the current picture shown: {}", span(part)))
}

fn notes(a: &Art) -> impl Iterator<Item = String> {
    a.notes.iter().map(|n| trf!("要確認：{}。{}", "Check: {}. {}", n.message, n.hint))
}

fn percent(v: f64) -> i64 {
    (v * 100.0).round() as i64
}

/// 範囲を、だいたいの場所と%で書く
fn area([x, y, w, h]: [f64; 4]) -> String {
    let third = |v: f64| (v * 3.0).floor().clamp(0.0, 2.0) as usize;
    let names = [
        [tr!("左上", "top left"), tr!("上", "top"), tr!("右上", "top right")],
        [tr!("左", "left"), tr!("中央", "center"), tr!("右", "right")],
        [tr!("左下", "bottom left"), tr!("下", "bottom"), tr!("右下", "bottom right")],
    ];
    let name = names[third(y + h / 2.0)][third(x + w / 2.0)];
    trf!("{name}（{}）", "{name} ({})", span([x, y, w, h]))
}

fn span([x, y, w, h]: [f64; 4]) -> String {
    let [l, r, t, b] = [x, x + w, y, y + h].map(percent);
    trf!("横{l}〜{r}%、縦{t}〜{b}%", "{l}-{r}% across, {t}-{b}% down")
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
