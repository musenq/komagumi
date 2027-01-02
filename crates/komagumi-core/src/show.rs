//! ページの構造と、計算後の位置。AIが次の編集を決めるために読む。

use serde::Serialize;

use crate::compose::{Arrangement, Q};
use crate::diagnostic::Diagnostic;
use crate::edit::round;
use crate::layout::Point;
use crate::manuscript::Language;
use crate::protect::is_locked;
use crate::spread::facing;
use crate::{Page, Project, Result, arrange, edit};

/// 位置と長さはページ左上からのmm。範囲は [左, 上, 右, 下]
#[derive(Debug, Serialize)]
pub struct PageView {
    pub page: u32,
    /// `komagumi apply` に渡す版
    pub version: String,
    /// 編集ロック中。編集は断られるので、直すなら、人に外してもらう
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    /// 読んでいる版。英語版なら `en`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edition: Option<&'static str>,
    pub size: [f64; 2],
    pub bleed: f64,
    /// 見開きで向かい合うページ。ページがなければ書かない
    #[serde(skip_serializing_if = "Option::is_none")]
    pub facing: Option<u32>,
    pub panels: Vec<PanelView>,
    /// 描く順。後のものが上
    pub balloons: Vec<BalloonView>,
    /// この版には出さない（`only` が別の言葉の）フキダシのID
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unseen: Vec<String>,
    /// ページ番号が占める範囲
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_number: Option<[f64; 4]>,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Serialize)]
pub struct PanelView {
    pub id: String,
    /// 切り抜く形。断ち切りの辺は紙の外まで延びる
    pub polygon: Vec<[f64; 2]>,
    /// `at` と `tail_to` の基準になる範囲
    pub frame: [f64; 4],
    pub image: Option<ImageView>,
    /// 原稿に書かれた、描く内容。`image` がなければ絵待ち
    #[serde(skip_serializing_if = "Option::is_none")]
    pub art: Option<String>,
    /// 1枚の絵でつながっている、向かいのページのコマ
    #[serde(skip_serializing_if = "Option::is_none")]
    pub joined: Option<JoinedView>,
    /// 枠線より手前に描く絵
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cutout: Option<CutoutView>,
    /// `keepout` の位置。原稿と違い、`at` と同じ基準の割合で、コマの切り抜きや `flip` を反映してある
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keepout: Vec<KeepoutView>,
}

#[derive(Debug, Serialize)]
pub struct JoinedView {
    pub page: u32,
    pub panel: String,
    /// `true` なら、絵は向かいのコマに書いてある。`false` なら、向かいのコマが、このコマの絵の続き
    pub continues: bool,
}

#[derive(Debug, Serialize)]
pub struct KeepoutView {
    pub label: String,
    /// [左, 上, 右, 下]
    pub at: [f64; 4],
}

#[derive(Debug, Serialize)]
pub struct CutoutView {
    pub path: String,
    /// 今の置き方を、原稿に書くときの値
    pub at: [f64; 2],
    pub height: f64,
    /// 人物を囲む範囲
    pub rect: [f64; 4],
    pub dpi: f64,
    /// 絵の中に、離れて写っている人物。左から順。2人以上いるときだけ
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub people: Vec<PersonView>,
}

#[derive(Debug, Serialize)]
pub struct PersonView {
    /// この人だけを使うときの `pick`
    pub pick: [f64; 2],
    /// 画像に対する割合 [左, 上, 右, 下]
    pub rect: [f64; 4],
}

#[derive(Debug, Serialize)]
pub struct ImageView {
    pub path: String,
    /// 寸法（px）
    pub size: [u32; 2],
    /// 仕上がりで見えている範囲（画像に対する割合）
    pub visible: [f64; 4],
    pub dpi: f64,
}

#[derive(Debug, Serialize)]
pub struct BalloonView {
    pub id: String,
    /// 基準にするコマ。ページ全体なら `page`、コマの上なら `header`
    pub panel: String,
    pub shape: &'static str,
    /// 原稿に書かれた位置（`panel` に対する割合）
    pub at: [f64; 2],
    pub center: [f64; 2],
    /// フキダシの幅と高さ
    pub size: [f64; 2],
    /// 文字が占める範囲
    pub text_rect: [f64; 4],
    /// しっぽの先
    pub tail_tip: Option<[f64; 2]>,
    /// つなぐ相手
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connect_to: Option<String>,
    /// コマの枠の中だけに描くか
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub clip: bool,
    /// 文字の大きさ（級）
    pub font_size: f64,
    /// 折ったあとの行。ルビの読みは含まない
    pub lines: Vec<String>,
    /// 英語版で読んだときの、もとの日本語のセリフ。英語版だけのフキダシにはない
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original: Option<String>,
    /// 英語のセリフがまだなく、日本語のまま組んでいる
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub untranslated: bool,
}

fn point(p: Point) -> [f64; 2] {
    p.map(|v| round(v, 2))
}

fn rect(r: [f32; 4], digits: i32) -> [f64; 4] {
    r.map(|v| round(v, digits))
}

/// `source` を `number` ページの原稿として読み、配置を返す
pub fn show(project: &Project, number: u32, source: &str) -> Result<PageView> {
    let page = project.parse_page(number, source)?;
    let a = arrange(project, &page)?;
    let facing = facing(&project.book.page, number).filter(|n| project.page_path(*n).exists());
    let edition = project.book.edited().map(Language::code);
    Ok(PageView { facing, edition, ..view(number, source, &page, a) })
}

fn view(number: u32, source: &str, page: &Page, a: Arrangement) -> PageView {
    let panels = a
        .panels
        .iter()
        .map(|p| PanelView {
            id: p.id.clone(),
            polygon: p.shape.clip.0.iter().map(|p| point(*p)).collect(),
            frame: rect(p.shape.frame.bounds(), 2),
            image: p.image.as_ref().map(|(_, fit)| ImageView {
                path: page
                    .panels
                    .iter()
                    .find(|q| q.id == p.id)
                    .map(|q| p.joint.as_ref().map_or(q, |j| &j.source))
                    .and_then(|q| q.image.as_ref())
                    .map(|i| i.display().to_string())
                    .unwrap_or_default(),
                size: fit.image.map(|v| v as u32),
                visible: rect(fit.visible(&p.shape.clip, a.size), 3),
                dpi: round(fit.dpi(), 0),
            }),
            art: page.panels.iter().find(|q| q.id == p.id).and_then(|q| q.art.clone()),
            joined: p.joint.as_ref().map(|j| JoinedView {
                page: j.page,
                panel: j.other.clone(),
                continues: j.continues,
            }),
            cutout: p.cutout.as_ref().map(|c| {
                let (at, height) = c.place(&p.shape.frame);
                let written = page.panels.iter().find(|q| q.id == p.id).and_then(|q| q.cutout.as_ref());
                let people = c
                    .figure
                    .pieces
                    .iter()
                    .map(|m| PersonView { pick: m.at.map(|v| round(v, 3)), rect: rect(m.rect, 3) });
                CutoutView {
                    path: written.map(|c| c.image.display().to_string()).unwrap_or_default(),
                    at: at.map(|v| round(v, 3)),
                    height: round(height, 3),
                    rect: rect(c.rect, 2),
                    dpi: round(c.fit.dpi(), 0),
                    people: if c.figure.pieces.len() > 1 { people.collect() } else { vec![] },
                }
            }),
            keepout: p
                .keepout
                .iter()
                .map(|(label, [l, t, r, b])| {
                    let ([l, t], [r, b]) = (p.shape.frame.ratio([*l, *t]), p.shape.frame.ratio([*r, *b]));
                    KeepoutView { label: label.clone(), at: rect([l, t, r, b], 2) }
                })
                .collect(),
        })
        .collect();
    let balloons = a
        .balloons
        .iter()
        .zip(&page.balloons)
        .map(|(b, source)| BalloonView {
            id: b.id.clone(),
            panel: b.panel.clone(),
            shape: b.shape().name(),
            at: source.at.map(|v| round(v, 4)),
            center: point(b.center),
            size: point(b.radius.map(|r| r * 2.0)),
            text_rect: rect(b.text_rect(), 2),
            tail_tip: b.tip.map(point),
            connect_to: b.connect_to.clone(),
            clip: b.clip.is_some(),
            font_size: round(b.font_size / Q, 1),
            lines: b.text.line_texts.clone(),
            original: source.original.clone(),
            untranslated: source.untranslated,
        })
        .collect();
    PageView {
        page: number,
        version: edit::version(source),
        locked: is_locked(source),
        edition: None,
        size: point(a.size),
        bleed: round(a.bleed, 2),
        facing: None,
        panels,
        balloons,
        unseen: page.unseen.iter().map(|b| b.id.clone()).collect(),
        page_number: a.number.as_ref().map(|n| rect(n.area().bounds(), 2)),
        diagnostics: a.diagnostics,
    }
}
