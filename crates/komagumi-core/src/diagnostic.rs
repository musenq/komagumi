//! 自動検査の結果。人には文で、AIにはJSONで同じ内容を返す。

use serde::Serialize;

use crate::Error;
use crate::edit::Edit;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Rule {
    /// 原稿を読めない
    InvalidManuscript,
    /// 画像を読めない
    ImageUnreadable,
    /// コマの形がつぶれている
    PanelCollapsed,
    /// 文字がフキダシからはみ出す
    TextOverflow,
    /// 書体にない文字
    MissingGlyph,
    /// 文字がほかのフキダシの下に隠れる
    TextHidden,
    /// 文字がコマの枠で切れる
    TextCut,
    /// 見開きの絵が、向かいのページのコマとつながらない
    SpreadBroken,
    /// 裁断で文字が切れる
    OutOfPage,
    /// 断ち切りにできない辺
    BleedInner,
    /// `focus` が画像の端で止まった
    FocusStopped,
    /// 見せたい範囲がコマやページの端で切れる
    KeepoutCut,
    /// 見せたい範囲をフキダシが隠す
    CoversKeepout,
    /// 飛び出す絵の背景が透明でない
    CutoutOpaque,
    /// 飛び出した所が、飛び出してよい辺に入れていない辺の延長で切れる
    CutoutCut,
    /// 画像が粗い
    LowResolution,
    /// フキダシの位置と読む順が合わない
    ReadingOrder,
    /// 文字が小さすぎる
    TextTooSmall,
    /// しっぽが話す人に届かない
    TailTarget,
    /// フキダシや描き文字が重なっている
    BalloonOverlap,
    /// しっぽが別のフキダシを横切る
    TailCrossesBalloon,
    /// フキダシの形が裁断で切れる
    BalloonNearEdge,
    /// 描き文字がコマの境をまたぐ
    TextAcrossPanel,
    /// 1ページのコマが多すぎる
    ManyPanels,
    /// 見開きの絵の、上か下の辺が、谷間で食い違う
    SpreadStep,
    /// 横のコマの間が、段の間より広い
    GapOrder,
    /// とじる側の断ち切り。印刷するときだけ調べる
    BleedBinding,
    /// 見せたい範囲が、見開きの谷間にかかる。印刷するときだけ調べる
    KeepoutFold,
    /// セリフが余白にはみ出す。印刷するときだけ調べる
    TextInMargin,
    /// 描く内容（`art`）は決まっているが、絵がまだない。印刷するときと、書き出すときだけ知らせる
    AwaitingArt,
    /// 本にしにくいページ数。印刷するときだけ調べる
    PageCount,
    /// 英語版のセリフがまだない
    Untranslated,
    /// フォントが記録と違う
    FontChanged,
}

impl Rule {
    pub fn severity(self) -> Severity {
        match self {
            Self::InvalidManuscript
            | Self::ImageUnreadable
            | Self::PanelCollapsed
            | Self::TextOverflow
            | Self::MissingGlyph
            | Self::TextHidden
            | Self::TextCut
            | Self::SpreadBroken
            | Self::OutOfPage => Severity::Error,
            _ => Severity::Warning,
        }
    }

    /// 印刷するときだけ調べるもの
    pub fn print_only(self) -> bool {
        matches!(
            self,
            Self::BleedBinding | Self::KeepoutFold | Self::TextInMargin | Self::AwaitingArt | Self::PageCount
        )
    }

    /// JSONと同じ名前
    pub fn name(self) -> &'static str {
        match self {
            Self::InvalidManuscript => "invalid-manuscript",
            Self::ImageUnreadable => "image-unreadable",
            Self::PanelCollapsed => "panel-collapsed",
            Self::TextOverflow => "text-overflow",
            Self::MissingGlyph => "missing-glyph",
            Self::TextHidden => "text-hidden",
            Self::TextCut => "text-cut",
            Self::SpreadBroken => "spread-broken",
            Self::SpreadStep => "spread-step",
            Self::KeepoutFold => "keepout-fold",
            Self::OutOfPage => "out-of-page",
            Self::BleedInner => "bleed-inner",
            Self::FocusStopped => "focus-stopped",
            Self::KeepoutCut => "keepout-cut",
            Self::CoversKeepout => "covers-keepout",
            Self::CutoutOpaque => "cutout-opaque",
            Self::CutoutCut => "cutout-cut",
            Self::LowResolution => "low-resolution",
            Self::ReadingOrder => "reading-order",
            Self::TextTooSmall => "text-too-small",
            Self::TailTarget => "tail-target",
            Self::BalloonOverlap => "balloon-overlap",
            Self::TailCrossesBalloon => "tail-crosses-balloon",
            Self::BalloonNearEdge => "balloon-near-edge",
            Self::TextAcrossPanel => "text-across-panel",
            Self::ManyPanels => "many-panels",
            Self::GapOrder => "gap-order",
            Self::BleedBinding => "bleed-binding",
            Self::TextInMargin => "text-in-margin",
            Self::AwaitingArt => "awaiting-art",
            Self::PageCount => "page-count",
            Self::Untranslated => "untranslated",
            Self::FontChanged => "font-changed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Diagnostic {
    pub rule: Rule,
    pub severity: Severity,
    /// 対象。コマは `p1`、フキダシは `p1/b1`
    pub target: String,
    pub message: String,
    /// 直し方
    pub hint: String,
    /// 直し方の候補。1つを選んで `komagumi apply` に渡せる
    pub fixes: Vec<Edit>,
}

impl Diagnostic {
    pub fn new(rule: Rule, target: impl Into<String>, message: impl Into<String>, hint: impl Into<String>) -> Self {
        let severity = rule.severity();
        Self { rule, severity, target: target.into(), message: message.into(), hint: hint.into(), fixes: vec![] }
    }

    /// 原稿を読めないとき
    pub fn unreadable(e: &Error) -> Self {
        Self::new(
            Rule::InvalidManuscript,
            "page",
            e.to_string(),
            tr!("komagumi format で書き方を確かめてください", "Run komagumi format to check the manuscript syntax"),
        )
    }

    pub fn fix(mut self, edit: impl Into<Option<Edit>>) -> Self {
        self.fixes.extend(edit.into());
        self
    }
}

impl std::fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self { target, rule, message, hint, .. } = self;
        f.write_str(&trf!("{target} [{}] {message}。{hint}", "{target} [{}] {message}. {hint}", rule.name()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_match_the_json() {
        for rule in [
            Rule::InvalidManuscript,
            Rule::TextOverflow,
            Rule::TextHidden,
            Rule::TailCrossesBalloon,
            Rule::BalloonNearEdge,
            Rule::FontChanged,
            Rule::Untranslated,
            Rule::CutoutOpaque,
            Rule::CutoutCut,
            Rule::ManyPanels,
            Rule::GapOrder,
            Rule::BleedBinding,
            Rule::TextInMargin,
            Rule::AwaitingArt,
            Rule::PageCount,
            Rule::SpreadBroken,
            Rule::SpreadStep,
            Rule::KeepoutFold,
        ] {
            assert_eq!(serde_json::to_value(rule).unwrap(), rule.name());
        }
    }
}
