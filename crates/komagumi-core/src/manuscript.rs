//! 原稿ファイルの構造と、読み込み時の検証。

use std::collections::{BTreeMap, HashSet};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use schemars::JsonSchema;
use serde::Deserialize;
use serde::de::value::MapAccessDeserializer;
use serde::de::{MapAccess, Visitor};
use serde_json::{Value, json};

use crate::edit::round;
use crate::locale::english;
use crate::scene::{Color, Shadow};
use crate::{Error, Result};

pub const SCHEMA: u32 = 1;
pub const BOOK_FILE: &str = "komagumi.toml";
/// フキダシの `panel` に書くと、コマではなくページ全体を基準にする。同じIDのコマがあれば、コマのほうになる
pub const WHOLE_PAGE: &str = "page";
/// フキダシの `panel` に書くと、1段目のコマより上（紙の上の端から、余白と `layout.top` を足した所まで）を基準にする
pub const HEADER: &str = "header";

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(description = tr!("`komagumi.toml`：作品全体の設定", "`komagumi.toml`: settings of the whole project"))]
pub struct Book {
    #[schemars(description = tr!("原稿フォーマットのバージョン（現在は 1）", "Version of the manuscript format (currently 1)"))]
    #[schemars(extend("const" = SCHEMA))]
    pub schema: u32,
    #[schemars(description = tr!(
        "作品名。PDFと電子書籍のタイトルに使用される",
        "Title of the work. Used as the title of PDFs and e-books"
    ))]
    #[serde(default)]
    pub title: String,
    #[schemars(description = tr!(
        "作品の言語。`ja` は日本語、`en` は英語。`en` では横書き・左開き・英語用フォントと改行ルールが初期値になる",
        "Language of the project: `ja` = Japanese, `en` = English. With `en`, the defaults are horizontal text, reading from left to right, and fonts and line breaks for English"
    ))]
    #[serde(default)]
    pub language: Language,
    #[schemars(description = tr!(
        "作者名。`[\"原作者\", \"作画者\"]` のように複数指定できる。PDFと電子書籍のメタデータに反映される",
        "Authors. You can list several, such as `[\"Writer\", \"Artist\"]`. Added to the metadata of PDFs and e-books"
    ))]
    #[serde(default)]
    pub authors: Vec<String>,
    #[schemars(description = tr!(
        "電子書籍の表紙画像（作品フォルダからの相対パス）。省略すると1ページ目が表紙になる",
        "Cover image of the e-book (path from the project folder). Page 1 is the cover if omitted"
    ))]
    pub cover: Option<PathBuf>,
    #[schemars(description = tr!("判型と余白の設定（単位はmm）", "Page size and margins (in mm)"))]
    #[serde(default)]
    pub page: PageSetup,
    #[schemars(description = tr!(
        "スタイル定義。フキダシの `style` で名前を指定する。`normal` は省略しても使用できる",
        "Styles. Balloons refer to them by name with `style`. `normal` can be used even if it is not defined"
    ))]
    #[serde(default)]
    pub styles: BTreeMap<String, Style>,
    #[schemars(description = tr!(
        "日本語作品の英語版設定。タイトルやスタイルなど日本語版と異なる項目のみ記述する。セリフは各フキダシの `en` に記述する",
        "Settings of the English edition of a Japanese project. Write only what differs from the Japanese edition, such as the title and styles. The dialogue goes in `en` of each balloon"
    ))]
    pub en: Option<BookEdition>,
    /// 英語版として開いているときの元作品
    #[serde(skip)]
    pub original: Option<Arc<Book>>,
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(description = tr!(
    "英語版の全体設定。省略した項目は日本語版の設定を引き継ぐ",
    "Settings of the English edition. Keys left out are shared with the Japanese edition"
))]
pub struct BookEdition {
    #[schemars(description = tr!("英語版の作品名", "Title of the English edition"))]
    pub title: Option<String>,
    #[schemars(description = tr!("英語版の作者名", "Authors shown in the English edition"))]
    pub authors: Option<Vec<String>>,
    #[schemars(description = tr!("英語版の電子書籍表紙画像", "Cover image of the English e-book"))]
    pub cover: Option<PathBuf>,
    #[schemars(description = tr!(
        "英語版のスタイル上書き。`[en.styles.normal]` のように日本語版のスタイル名で指定する。色や枠線は日本語版と共通",
        "Style overrides for the English edition, under the name of the Japanese style, such as `[en.styles.normal]`. Colors and outlines are shared with the Japanese edition"
    ))]
    #[serde(default)]
    pub styles: BTreeMap<String, StyleEdition>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(description = tr!(
    "英語版のスタイル設定。省略した項目は日本語版のスタイルから自動算出される",
    "Style of the English edition. Keys left out are worked out from the Japanese style"
))]
pub struct StyleEdition {
    #[schemars(description = tr!(
        "フォント。省略すると日本語版が gothic なら bangers、それ以外は comic",
        "Font. If omitted, bangers when the Japanese edition uses gothic, and comic otherwise"
    ))]
    pub font: Option<String>,
    #[schemars(description = tr!(
        "文字サイズ（級）。省略すると日本語版の0.7倍（下限12級）",
        "Text size (Q). If omitted, 0.7 times the size in the Japanese edition (at least 12 Q)"
    ))]
    pub size: Option<f32>,
    #[schemars(description = tr!(
        "行送り（文字サイズに対する倍率）。省略すると 1.15",
        "Line height, relative to the text size. 1.15 if omitted"
    ))]
    pub line_height: Option<f32>,
    #[schemars(description = tr!(
        "字間（文字サイズに対する割合）。省略すると 0",
        "Space between letters, relative to the text size. 0 if omitted"
    ))]
    #[schemars(range(min = -0.5, max = 3.0))]
    pub letter_spacing: Option<f32>,
    #[schemars(description = tr!("英字をすべて大文字で描画する。省略すると `true`", "Draws all letters as capitals. `true` if omitted"))]
    pub uppercase: Option<bool>,
    #[schemars(description = tr!(
        "`**語句**` で強調した部分のフォントとサイズ。省略すると斜体",
        "Font and size of text emphasized with `**words**`. Italic if omitted"
    ))]
    pub emphasis: Option<FacePart>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = tr!("作品の言語", "Language of the project"))]
pub enum Language {
    #[schemars(description = tr!("日本語", "Japanese"))]
    #[default]
    Ja,
    #[schemars(description = tr!("英語", "English"))]
    En,
}

impl Language {
    pub const ALL: [Self; 2] = [Self::Ja, Self::En];

    /// 原稿と、PDFと電子書籍に書く名前
    pub fn code(self) -> &'static str {
        match self {
            Self::Ja => "ja",
            Self::En => "en",
        }
    }
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct PageSetup {
    #[schemars(description = tr!("仕上がり寸法 [幅, 高さ]（mm）", "Trimmed size [width, height] (mm)"))]
    pub size: [f32; 2],
    #[schemars(description = tr!("塗り足し（mm）", "Bleed area (mm)"))]
    pub bleed: f32,
    #[schemars(description = tr!("コマを置く範囲までの余白（mm）", "Margins around the area for panels (mm)"))]
    pub margin: Margin,
    #[schemars(description = tr!("コマとコマの間隔（mm）", "Space between panels (mm)"))]
    pub gutter: Gutter,
    #[schemars(description = tr!("枠線の太さ（mm）", "Thickness of panel frames (mm)"))]
    pub border: f32,
    #[schemars(description = tr!("コマの枠線の色。`\"#384250\"` のように書く", "Color of panel frames, such as `\"#384250\"`"))]
    pub border_color: Color,
    #[schemars(description = tr!(
        "フキダシの線の色。省略すると `border_color` と同じ",
        "Color of balloon outlines. Same as `border_color` if omitted"
    ))]
    pub balloon_border_color: Option<Color>,
    #[schemars(description = tr!(
        "ページの背景色（紙の色）。画像のないコマや透過部分にも表示される。ページ単位で変える場合は `[layout]` に指定する",
        "Background color of the page (paper color). It also shows in panels without an image and behind transparent images. To change it on one page, set it in `[layout]`"
    ))]
    pub background_color: Color,
    #[schemars(description = tr!(
        "ページ番号（ノンブル）を下の余白に表示する。`true` または `{ start = 1, position = \"outer\" }` で指定する",
        "Shows the page number in the bottom margin. Write `true` or, for example, `{ start = 1, position = \"outer\" }`"
    ))]
    pub page_number: Option<PageNumber>,
    #[schemars(description = tr!(
        "1ページ目を見開きの左右どちらに配置するか。省略すると1ページ目が単独で始まる冊子形式\n（右から左へ読む場合は `left`、左から右へ読む場合は `right`）",
        "Side of the spread that page 1 is on. If omitted, page 1 stands alone, as in an ordinary book\n(`left` when reading right to left, `right` when reading left to right)"
    ))]
    pub first_side: Option<Side>,
    #[schemars(description = tr!(
        "読む方向。`rtl` は右から左、`ltr` は左から右。省略すると日本語作品は `rtl`、英語作品は `ltr`",
        "Reading direction: `rtl` = right to left, `ltr` = left to right. If omitted, `rtl` for Japanese projects and `ltr` for English ones"
    ))]
    #[serde(rename = "direction")]
    pub written_direction: Option<Direction>,
    /// 省略したときの値も決めた、読む向き
    #[serde(skip)]
    pub direction: Direction,
}

impl Default for PageSetup {
    fn default() -> Self {
        Self {
            size: [182.0, 257.0],
            bleed: 3.0,
            margin: Margin::default(),
            gutter: Gutter::default(),
            border: 0.8,
            border_color: Color::BLACK,
            balloon_border_color: None,
            background_color: Color::WHITE,
            page_number: None,
            first_side: None,
            written_direction: None,
            direction: Direction::Rtl,
        }
    }
}

impl PageSetup {
    /// 1ページ目を置く側
    pub fn first_side(&self) -> Side {
        self.first_side.unwrap_or(match self.direction {
            Direction::Rtl => Side::Left,
            Direction::Ltr => Side::Right,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = tr!("見開きの左右", "Left or right side of a spread"))]
pub enum Side {
    Left,
    Right,
}

impl Side {
    /// 1ページ目がこちら側のとき、`page` ページ目が来る側
    pub fn of(self, page: u32) -> Self {
        match (page % 2, self) {
            (1, side) => side,
            (_, Self::Left) => Self::Right,
            (_, Self::Right) => Self::Left,
        }
    }
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[schemars(description = tr!("ページ番号の書き方", "How page numbers are written"))]
// 訳さない：英語は `EXPECTED` に書く
#[serde(
    untagged,
    expecting = "page_number は true か、{ start = 1, position = \"outer\", style = \"スタイル名\" } の形で書いてください（position は outer、center、inner、hidden のどれか）"
)]
pub enum PageNumber {
    #[schemars(description = tr!("標準の置き方で入れるか", "Whether to show page numbers in the standard position"))]
    Simple(bool),
    #[schemars(description = tr!("置き方を決めて入れる", "Shows page numbers with these settings"))]
    Placed(NumberSetup),
}

impl PageNumber {
    /// 番号を入れないなら `None`
    pub fn setup(&self) -> Option<NumberSetup> {
        match self {
            Self::Simple(on) => on.then(NumberSetup::default),
            Self::Placed(setup) => Some(setup.clone()),
        }
    }
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct NumberSetup {
    #[schemars(description = tr!("`pages/001.toml` の開始番号", "Number given to `pages/001.toml`"))]
    pub start: u32,
    #[schemars(description = tr!("配置位置（いずれも下の余白）", "Position (always in the bottom margin)"))]
    pub position: NumberPosition,
    #[schemars(description = tr!(
        "スタイル名。省略すると背景色に応じた黒または白の12級で描画される",
        "Name of a style. If omitted, the number is 12 Q and black or white depending on the background color"
    ))]
    pub style: Option<String>,
}

impl NumberSetup {
    /// `pages` の `page` 番目のファイルに入れる番号
    pub fn of(&self, page: u32) -> u32 {
        page.saturating_sub(1).saturating_add(self.start)
    }
}

impl Default for NumberSetup {
    fn default() -> Self {
        Self { start: 1, position: NumberPosition::Outer, style: None }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum NumberPosition {
    #[schemars(description = tr!("見開きの外側", "Outside of the spread"))]
    Outer,
    #[schemars(description = tr!("中央", "Center"))]
    Center,
    #[schemars(description = tr!("見開きの内側（のど・綴じ側）", "Inside of the spread (spine side)"))]
    Inner,
    #[schemars(description = tr!(
        "隠しノンブル。通常は非表示で、`komagumi export --for` などの印刷用出力時のみ、のど側の端に小さく配置する",
        "Hidden page number. Not shown normally; placed small at the spine edge only when exporting for print, such as with `komagumi export --for`"
    ))]
    Hidden,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Margin {
    #[schemars(description = tr!("上の余白（mm）", "Top margin (mm)"))]
    pub top: f32,
    #[schemars(description = tr!("下の余白（mm）", "Bottom margin (mm)"))]
    pub bottom: f32,
    #[schemars(description = tr!("左の余白（mm）", "Left margin (mm)"))]
    pub left: f32,
    #[schemars(description = tr!("右の余白（mm）", "Right margin (mm)"))]
    pub right: f32,
}

impl Default for Margin {
    fn default() -> Self {
        Self { top: 14.0, bottom: 14.0, left: 13.0, right: 13.0 }
    }
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Gutter {
    #[schemars(description = tr!("段と段の間", "Space between rows"))]
    pub rows: f32,
    #[schemars(description = tr!("同じ段のコマの間", "Space between panels in a row"))]
    pub panels: f32,
}

impl Default for Gutter {
    fn default() -> Self {
        Self { rows: 6.0, panels: 3.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Rtl,
    Ltr,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Style {
    #[schemars(description = tr!(
        "内蔵フォント名（antique / gothic、英語用は comic / comic-italic / bangers）または作品フォルダからの相対パス",
        "Name of a built-in font (antique / gothic, or for English comic / comic-italic / bangers), or the path of a font file from the project folder"
    ))]
    pub font: String,
    #[schemars(description = tr!("文字サイズ（級。1級 = 0.25mm）", "Text size (Q; 1 Q = 0.25 mm)"))]
    pub size: f32,
    #[schemars(description = tr!("行送り（文字サイズに対する倍率）", "Line height, relative to the text size"))]
    #[serde(default = "default_line_height")]
    pub line_height: f32,
    #[schemars(description = tr!(
        "文字色。`\"#384250\"` のように指定する。`[\"#ff9a3c\", \"#ff5277\"]` のように2色指定すると上下グラデーションになる",
        "Text color, such as `\"#384250\"`. Two colors, such as `[\"#ff9a3c\", \"#ff5277\"]`, make a gradient from top to bottom"
    ))]
    #[serde(default)]
    pub color: TextColor,
    #[schemars(description = tr!("文字フチの太さ（mm）", "Thickness of the text outline (mm)"))]
    #[serde(default)]
    pub outline: f32,
    #[schemars(description = tr!("フチの色", "Color of the text outline"))]
    #[serde(default = "white")]
    pub outline_color: Color,
    #[schemars(description = tr!("フチの外側に重ねる二重フチの太さ（mm）", "Thickness of a second outline around the first one (mm)"))]
    #[serde(default)]
    pub outer_outline: f32,
    #[schemars(description = tr!("外側フチの色", "Color of the second outline"))]
    #[serde(default = "black")]
    pub outer_outline_color: Color,
    #[schemars(description = tr!(
        "文字の影。`{ offset = [0.6, 0.6], color = \"#384250\", opacity = 0.3 }` のように指定する",
        "Shadow of the text, such as `{ offset = [0.6, 0.6], color = \"#384250\", opacity = 0.3 }`"
    ))]
    pub shadow: Option<Shadow>,
    #[schemars(description = tr!(
        "字間（文字サイズに対する割合）。負の値で詰める",
        "Space between letters, relative to the text size. Negative values tighten"
    ))]
    #[serde(default)]
    #[schemars(range(min = -0.5, max = 3.0))]
    pub letter_spacing: f32,
    #[schemars(description = tr!(
        "フキダシの背景色。`shape = \"none\"` では無視される（以降のフキダシ装飾項目も同様）",
        "Fill color of the balloon. Ignored with `shape = \"none\"` (as are the other keys for balloon decoration below)"
    ))]
    #[serde(default = "white")]
    pub fill_color: Color,
    #[schemars(description = tr!(
        "フキダシ背景の不透明度（0〜1）。小さいほど下の絵が透ける",
        "Opacity of the balloon fill (0 to 1). The smaller it is, the more the art shows through"
    ))]
    #[serde(default = "one")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub fill_opacity: f32,
    #[schemars(description = tr!(
        "フキダシ枠線の色。省略すると `[page]` の `balloon_border_color` を使用",
        "Color of the balloon outline. `balloon_border_color` in `[page]` if omitted"
    ))]
    pub border_color: Option<Color>,
    #[schemars(description = tr!("フキダシ枠線の太さ（mm）。0で枠線なし", "Thickness of the balloon outline (mm). 0 for no outline"))]
    #[serde(default = "balloon_border")]
    pub border_width: f32,
    #[schemars(description = tr!(
        "角丸の半径（mm）。`shape = \"box\"` のみ有効。大きくするとカプセル型の帯になる",
        "Radius of the corners (mm). Only for `shape = \"box\"`. Large values make a pill-shaped band"
    ))]
    #[serde(default)]
    pub corner_radius: f32,
    #[schemars(description = tr!(
        "文字と枠線の間の内側余白 [横, 縦]（mm）。`size` を省略した `shape = \"box\"` のみ有効。省略時は文字サイズから自動決定",
        "Space between the text and the outline [horizontal, vertical] (mm). Only for `shape = \"box\"` without `size`. Based on the text size if omitted"
    ))]
    pub padding: Option<[f32; 2]>,
    #[schemars(description = tr!(
        "枠線の内側に引く二重線の間隔（mm）。1.0前後が目安。0で無効",
        "Distance of a second line inside the outline (mm). About 1.0 is typical. 0 turns it off"
    ))]
    #[serde(default)]
    pub double_border: f32,
    #[schemars(description = tr!("フキダシの影。指定形式は `shadow` と同じ", "Shadow of the balloon, written like `shadow`"))]
    pub balloon_shadow: Option<Shadow>,
    #[schemars(description = tr!("漢字のみフォントやサイズを変更する設定", "A different font or size for kanji only"))]
    pub kanji: Option<FacePart>,
    #[schemars(description = tr!(
        "かな・約物のみフォントやサイズを変更する設定",
        "A different font or size for kana and Japanese punctuation only"
    ))]
    pub kana: Option<FacePart>,
    #[schemars(description = tr!(
        "`**語句**` で強調した部分のフォントやサイズ。省略時は日本語で太いゴシック体、英語で斜体",
        "Font and size of text emphasized with `**words**`. If omitted, bold gothic in Japanese and italic in English"
    ))]
    pub emphasis: Option<FacePart>,
    #[schemars(description = tr!(
        "英字をすべて大文字で描画する。原稿自体は通常の大文字・小文字で記述できる",
        "Draws all letters as capitals. The manuscript itself can keep normal upper and lower case"
    ))]
    #[serde(default)]
    pub uppercase: bool,
    #[schemars(description = tr!(
        "フキダシで `style` を省略したときに、このスタイルを自動適用する形状のリスト（例: `[\"burst\"]`）",
        "Balloon shapes that use this style when `style` is omitted (for example, `[\"burst\"]`)"
    ))]
    #[serde(default)]
    pub shapes: Vec<Shape>,
}

impl Style {
    /// 書体と大きさ（級）のほかは標準のスタイル
    pub fn plain(font: &str, size: f32) -> Self {
        Self {
            font: font.into(),
            size,
            line_height: default_line_height(),
            color: TextColor::default(),
            outline: 0.0,
            outline_color: Color::WHITE,
            outer_outline: 0.0,
            outer_outline_color: Color::BLACK,
            shadow: None,
            letter_spacing: 0.0,
            fill_color: Color::WHITE,
            fill_opacity: 1.0,
            border_color: None,
            border_width: balloon_border(),
            corner_radius: 0.0,
            padding: None,
            double_border: 0.0,
            balloon_shadow: None,
            kanji: None,
            kana: None,
            emphasis: None,
            uppercase: false,
            shapes: vec![],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, JsonSchema)]
#[schemars(description = tr!("文字の色", "Color of the text"))]
// 訳さない：英語は `EXPECTED` に書く
#[serde(
    untagged,
    expecting = "color は \"#384250\" のように、# と16進数6桁で書いてください。上から下へ色を変えるなら [\"#ff9a3c\", \"#ff5277\"] のように2つ書きます"
)]
pub enum TextColor {
    #[schemars(description = tr!("1色", "One color"))]
    Plain(Color),
    #[schemars(description = tr!("上の端と下の端の色", "Colors at the top and the bottom"))]
    Gradient([Color; 2]),
}

impl Default for TextColor {
    fn default() -> Self {
        Self::Plain(Color::BLACK)
    }
}

impl From<Color> for TextColor {
    fn from(color: Color) -> Self {
        Self::Plain(color)
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(description = tr!("一部の文字だけに使う書体", "Font for only some of the letters"))]
pub struct FacePart {
    #[schemars(description = tr!("省略するとスタイルの `font`", "`font` of the style if omitted"))]
    pub font: Option<String>,
    #[schemars(description = tr!("大きさの倍率。字送りは変えない", "Magnification. The advance of the letters does not change"))]
    #[serde(default = "one")]
    pub scale: f32,
    #[schemars(description = tr!(
        "右へずらす量（文字の大きさに対する割合）。縦書きのときだけ効く",
        "Offset to the right, relative to the text size. Only for vertical text"
    ))]
    #[serde(default)]
    pub shift: f32,
}

fn black() -> Color {
    Color::BLACK
}
fn white() -> Color {
    Color::WHITE
}

fn balloon_border() -> f32 {
    0.5
}

fn default_line_height() -> f32 {
    1.4
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(description = tr!("`pages/NNN.toml`：1ページの原稿", "`pages/NNN.toml`: the manuscript of one page"))]
pub struct Page {
    #[schemars(description = tr!("原稿形式の版。今は 1", "Version of the manuscript format (currently 1)"))]
    #[schemars(extend("const" = SCHEMA))]
    pub schema: u32,
    #[schemars(description = tr!(
        "編集ロック。`true` の場合、完成済みページとして変更を拒否する。エディタまたは `komagumi protect` で切り替える",
        "Page lock. With `true`, the page is finished and changes are refused. Switch it in the editor or with `komagumi protect`"
    ))]
    #[serde(default)]
    pub locked: bool,
    #[schemars(description = tr!("段と比率によるコマ割り", "Panel layout, made of rows and ratios"))]
    #[serde(default)]
    pub layout: Layout,
    #[schemars(description = tr!("コマ。`[[panel]]` で1つずつ書く", "Panels, each written as `[[panel]]`"))]
    #[serde(default, rename = "panel")]
    pub panels: Vec<Panel>,
    #[schemars(description = tr!(
        "フキダシと描き文字。`[[balloon]]` で1つずつ、読む順に書く。後のものほど上に描く",
        "Balloons and sound effects, each written as `[[balloon]]` in reading order. Later ones are drawn in front"
    ))]
    #[serde(default, rename = "balloon")]
    pub balloons: Vec<Balloon>,
    /// `pages/` のファイル名の番号。ページ番号を入れるのに使う。分からなければ0
    #[serde(skip)]
    pub number: u32,
    /// この言葉の版には出さないフキダシ
    #[serde(skip)]
    pub unseen: Vec<Balloon>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    #[schemars(description = tr!("段。上から順に書く", "Rows, from top to bottom"))]
    #[serde(default)]
    pub rows: Vec<Row>,
    #[schemars(description = tr!(
        "1段目の上に余白とは別に追加する空きスペース（mm）。タイトル配置などに使用",
        "Extra space above the first row, besides the margin (mm). Used for titles and so on"
    ))]
    #[serde(default)]
    pub top: f32,
    #[schemars(description = tr!(
        "このページ固有の背景色（紙の色）。省略すると `komagumi.toml` の `background_color` を使用",
        "Background color of this page (paper color). `background_color` in `komagumi.toml` if omitted"
    ))]
    pub background_color: Option<Color>,
    #[schemars(description = tr!(
        "このページ固有のコマ間隔（mm）。省略した項目は `komagumi.toml` の `gutter` を使用",
        "Space between panels on this page (mm). Keys left out use `gutter` in `komagumi.toml`"
    ))]
    #[serde(default)]
    pub gutter: PageGutter,
    #[schemars(description = tr!(
        "このページにページ番号を表示するか。`komagumi.toml` で `page_number` が有効な場合のみ効く",
        "Whether to show the page number on this page. Only works when `page_number` is on in `komagumi.toml`"
    ))]
    #[serde(default = "yes")]
    pub page_number: bool,
    #[schemars(description = tr!(
        "このページから始まる話・章のタイトル。電子書籍の目次に反映される",
        "Title of the chapter that starts on this page. Shown in the contents of an e-book"
    ))]
    pub chapter: Option<String>,
    #[schemars(description = tr!("英語版のみの上書き設定", "Overrides for the English edition only"))]
    pub en: Option<LayoutEdition>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(description = tr!(
    "英語版のページ設定。コマ割りは日本語版と共通",
    "Page settings of the English edition. The panel layout is shared with the Japanese edition"
))]
pub struct LayoutEdition {
    #[schemars(description = tr!("英語版の話・章タイトル", "Chapter title of the English edition"))]
    pub chapter: Option<String>,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            rows: vec![],
            top: 0.0,
            background_color: None,
            gutter: PageGutter::default(),
            page_number: true,
            chapter: None,
            en: None,
        }
    }
}

impl Layout {
    /// このページの、境界ごとに書いていないときの空白
    pub fn gutter(&self, setup: &PageSetup) -> Gutter {
        Gutter {
            rows: self.gutter.rows.unwrap_or(setup.gutter.rows),
            panels: self.gutter.panels.unwrap_or(setup.gutter.panels),
        }
    }

    /// 入れ子をたどった所の段。`path` は [何段目, その段の何番目] の並びで、空ならページの段
    pub fn rows_at(&self, path: &[[usize; 2]]) -> Option<&[Row]> {
        path.iter().try_fold(self.rows.as_slice(), |rows, [row, at]| match rows.get(*row)?.panels.get(*at)? {
            Cell::Rows(stack) => Some(stack.rows.as_slice()),
            Cell::Panel(_) => None,
        })
    }
}

#[derive(Debug, Clone, Copy, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PageGutter {
    #[schemars(description = tr!("段と段の間", "Space between rows"))]
    pub rows: Option<f32>,
    #[schemars(description = tr!("同じ段のコマの間", "Space between panels in a row"))]
    pub panels: Option<f32>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Row {
    #[schemars(description = tr!("段の高さの比", "Height of the row, as a ratio"))]
    pub height: f32,
    #[schemars(description = tr!(
        "コマのID。読む順に書く。IDの代わりに `{ rows = [...] }` と書くと、その場所をさらに段に分ける",
        "Panel IDs, in reading order. Write `{ rows = [...] }` in place of an ID to divide that space into rows of its own"
    ))]
    pub panels: Vec<Cell>,
    #[schemars(description = tr!("コマの幅の比。省略すると等分", "Panel widths, as ratios. Equal if omitted"))]
    pub widths: Option<Vec<f32>>,
    #[schemars(description = tr!(
        "この段の下の境界の傾き（mm）。正の値で左端が下がり、右端が上がる",
        "Slant of the lower border of this row (mm). Positive values lower the left end and raise the right end"
    ))]
    #[serde(default)]
    pub slant: f32,
    #[schemars(description = tr!(
        "コマの間の境界の傾き（mm）。正の値で上端が右、下端が左に寄る",
        "Slant of the borders between panels (mm). Positive values move the top end right and the bottom end left"
    ))]
    #[serde(default)]
    pub lean: Vec<f32>,
    #[schemars(description = tr!(
        "この段と次の段の間の空白（mm）。0でくっつく。省略すると `gutter` の `rows`",
        "Space between this row and the next (mm). They touch at 0. `rows` of `gutter` if omitted"
    ))]
    pub gap_below: Option<f32>,
    #[schemars(description = tr!(
        "コマの間の空白（mm）。境界ごとに、読む順に書く。0でくっつく。書かなかった境界は `gutter` の `panels`",
        "Space between panels (mm), one value per border in reading order. They touch at 0. Borders left out use `panels` of `gutter`"
    ))]
    #[serde(default)]
    pub gap_between: Vec<f32>,
}

impl Row {
    /// この段にある全部のコマのID。読む順
    pub fn ids(&self) -> Vec<&str> {
        self.panels.iter().flat_map(Cell::ids).collect()
    }
}

#[derive(Debug, Clone, JsonSchema)]
#[schemars(untagged)]
#[schemars(description = tr!("段の中の1つの場所", "One place in a row"))]
pub enum Cell {
    #[schemars(description = tr!("コマのID", "Panel ID"))]
    Panel(String),
    #[schemars(description = tr!(
        "この場所だけの段。段をまたぐ縦長のコマの横に、コマを積むときに使う",
        "Rows inside this place only. Used to stack panels beside a tall panel that spans several rows"
    ))]
    Rows(Stack),
}

impl Cell {
    /// ここにある全部のコマのID。読む順
    pub fn ids(&self) -> Vec<&str> {
        match self {
            Self::Panel(id) => vec![id],
            Self::Rows(stack) => stack.rows.iter().flat_map(Row::ids).collect(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Stack {
    #[schemars(description = tr!(
        "段。書き方は `layout` の `rows` と同じ。`height` は、この中での比",
        "Rows, written like `rows` of `layout`. `height` is a ratio within this space"
    ))]
    pub rows: Vec<Row>,
}

/// 中の書き間違いを、そのままの言葉で伝えるため、自分で読み分ける
impl<'de> Deserialize<'de> for Cell {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct Either;
        impl<'de> Visitor<'de> for Either {
            type Value = Cell;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str(tr!(
                    "コマのID（\"p1\" など）か、縦に積むときの { rows = [...] }",
                    "a panel ID (such as \"p1\") or, to stack panels, { rows = [...] }"
                ))
            }
            fn visit_str<E>(self, id: &str) -> std::result::Result<Cell, E> {
                Ok(Cell::Panel(id.into()))
            }
            fn visit_map<A: MapAccess<'de>>(self, map: A) -> std::result::Result<Cell, A::Error> {
                Stack::deserialize(MapAccessDeserializer::new(map)).map(Cell::Rows)
            }
        }
        d.deserialize_any(Either)
    }
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Panel {
    #[schemars(description = tr!("ページ内で重複しない名前", "Name that is unique on the page"))]
    pub id: String,
    #[schemars(description = tr!(
        "作品フォルダからの画像のパス（PNG、JPEG、WebP）。フォルダの外は使えない",
        "Path of the image from the project folder (PNG, JPEG, or WebP). Files outside the folder cannot be used"
    ))]
    pub image: Option<PathBuf>,
    #[schemars(description = tr!(
        "画像のうち、コマの中心に置きたい点（0〜1）",
        "Point of the image to put at the center of the panel (0 to 1)"
    ))]
    #[serde(default = "center")]
    pub focus: [f32; 2],
    #[schemars(description = tr!("1でコマをちょうど覆う大きさ", "Magnification. At 1, the image just covers the panel"))]
    #[serde(default = "one")]
    #[schemars(range(min = 1.0))]
    pub zoom: f32,
    #[schemars(description = tr!(
        "画像を左右反転する。`focus` と `keepout` は、反転する前の画像の位置のまま書く",
        "Mirrors the image. `focus` and `keepout` stay written for the image before it is mirrored"
    ))]
    #[serde(default)]
    pub flip: bool,
    #[schemars(description = tr!(
        "保護領域（顔や手など隠したくない領域）。切れたり隠れたりしたときに警告が出る。`label` はしっぽの対象としても指定できる",
        "Protected areas (faces, hands, and so on that must not be hidden). You get a warning if one is cut or covered. `label` can also be the target of a tail"
    ))]
    #[serde(default)]
    pub keepout: Vec<Keepout>,
    #[schemars(description = tr!(
        "コマ枠より手前に描画する透過画像（人物の飛び出し表現など）",
        "Transparent image drawn in front of the frame (such as a person breaking out of the panel)"
    ))]
    pub cutout: Option<Cutout>,
    #[schemars(description = tr!("断ち切りにする辺（ページ外周に面した辺のみ）", "Edges that bleed (only edges on the outside of the page)"))]
    #[serde(default)]
    pub bleed: Vec<Edge>,
    #[schemars(description = tr!("コマ枠線を描画するか", "Whether to draw the frame"))]
    #[serde(default = "yes")]
    pub border: bool,
    #[schemars(description = tr!(
        "向かいのページのコマID。そのコマの画像を見開きでのどをまたいで連結描画する（片方のページのみに指定）。\n`image`、`focus`、`zoom`、`flip`、`keepout` は画像側のコマに記述する",
        "ID of a panel on the facing page. Its image continues across the spine into this panel (set this on one of the two pages only).\nWrite `image`, `focus`, `zoom`, `flip`, and `keepout` on the panel that has the image"
    ))]
    pub continues: Option<String>,
    #[schemars(description = tr!(
        "段組みを使わず、頂点座標（ページ左上からのmm）で自由な多角形を定義する",
        "Free shape given as a list of points (mm from the top left of the page), without using rows"
    ))]
    pub polygon: Option<Vec<[f32; 2]>>,
}

impl Cutout {
    /// 編集命令に書く値
    pub fn value(&self) -> Value {
        let all = |values: &[f32]| values.iter().map(|v| round(*v, 4)).collect::<Vec<_>>();
        let path = self.image.to_string_lossy().replace('\\', "/");
        let mut out = serde_json::Map::from_iter([("image".to_owned(), json!(path))]);
        let mut put = |key: &str, value: Value| _ = out.insert(key.to_owned(), value);
        if !self.edges.is_empty() {
            put("edges", self.edges.iter().map(|e| e.name()).collect());
        }
        if let Some(at) = self.at {
            put("at", json!(all(&at)));
        }
        if let Some(height) = self.height {
            put("height", json!(round(height, 4)));
        }
        if let Some(pick) = self.pick {
            put("pick", json!(all(&pick)));
        }
        if self.flip {
            put("flip", json!(true));
        }
        if !self.keepout.is_empty() {
            let keepout = self.keepout.iter().map(|k| json!({ "label": k.label, "rect": all(&k.rect) }));
            put("keepout", keepout.collect());
        }
        out.into()
    }
}

impl Panel {
    /// 絵と、飛び出す絵の、見せたい範囲
    pub fn keepouts(&self) -> impl Iterator<Item = &Keepout> {
        self.keepout.iter().chain(self.cutout.iter().flat_map(|c| &c.keepout))
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(description = tr!(
    "枠線より手前、フキダシより奥に描く人物。`at` と `height` を省略し、コマの `image` と縦横比が同じなら、`image` にぴったり重なる",
    "Figure drawn in front of the frame and behind the balloons. If `at` and `height` are omitted and the proportions match `image` of the panel, it lies exactly on top of `image`"
))]
pub struct Cutout {
    #[schemars(description = tr!(
        "作品フォルダからの画像のパス。人物だけを切り抜いた、背景が透明なPNGかWebP",
        "Path of the image from the project folder: a PNG or WebP of the figure with a transparent background"
    ))]
    pub image: PathBuf,
    #[schemars(description = tr!(
        "飛び出してよい辺。ほかの辺では枠線の内側で切れる。飛び出す所が横にも広いときは、左右も書く",
        "Edges the image may cross. At the other edges, it is clipped inside the frame. If the part that sticks out is also wide, add the left and right edges"
    ))]
    #[serde(default)]
    pub edges: Vec<Edge>,
    #[schemars(description = tr!(
        "人物の中心の位置。フキダシの `at` と同じく、コマに対する割合。透明な余白は数えない",
        "Center of the figure, relative to the panel like `at` of a balloon. Transparent space around it is not counted"
    ))]
    pub at: Option<[f32; 2]>,
    #[schemars(description = tr!(
        "人物の高さ。コマの高さに対する割合で、1なら同じ高さ。透明な余白は数えない",
        "Height of the figure, relative to the height of the panel (1 = the same height). Transparent space around it is not counted"
    ))]
    #[schemars(range(min = 0.01, max = 20.0))]
    pub height: Option<f32>,
    #[schemars(description = tr!(
        "何人かが離れて写っているとき、1人だけを使う。その人の体のどこかの点を、画像に対する割合 [横, 縦] で書く",
        "Uses only one of several separate figures. Write a point somewhere on it, relative to the image [horizontal, vertical]"
    ))]
    pub pick: Option<[f32; 2]>,
    #[schemars(description = tr!(
        "左右反転する。`pick` と `keepout` は、反転する前の画像の位置のまま書く",
        "Mirrors the image. `pick` and `keepout` stay written for the image before it is mirrored"
    ))]
    #[serde(default)]
    pub flip: bool,
    #[schemars(description = tr!(
        "この絵の中の、見せたい範囲。書き方と働きは、コマの `keepout` と同じ",
        "Protected areas in this image. They are written and work like `keepout` of a panel"
    ))]
    #[serde(default)]
    pub keepout: Vec<Keepout>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Keepout {
    #[schemars(description = tr!("「顔」「手」などの名前", "Name, such as \"face\" or \"hand\""))]
    pub label: String,
    #[schemars(description = tr!("画像に対する割合 [左, 上, 幅, 高さ]", "Area relative to the image [left, top, width, height]"))]
    pub rect: [f32; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    Top,
    Bottom,
    Left,
    Right,
}

impl Edge {
    pub const ALL: [Self; 4] = [Self::Top, Self::Bottom, Self::Left, Self::Right];

    /// 原稿に書く名前
    pub fn name(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Bottom => "bottom",
            Self::Left => "left",
            Self::Right => "right",
        }
    }
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Balloon {
    #[schemars(description = tr!("ページ内で重複しない名前", "Name that is unique on the page"))]
    pub id: String,
    #[schemars(description = tr!(
        "位置の基準にするコマのID。`header` で1段目の上部領域（タイトルなど）、`page` でページ全体を基準にする",
        "ID of the panel the position is relative to. `header` is the space above the first row (for titles and so on), and `page` is the whole page"
    ))]
    pub panel: String,
    #[schemars(description = tr!("フキダシの形状", "Shape of the balloon"))]
    #[serde(default)]
    pub shape: Shape,
    #[schemars(description = tr!(
        "`komagumi.toml` のスタイル名。省略すると `shapes` でこの形状に割り当てたスタイル、なければ `normal`",
        "Name of a style in `komagumi.toml`. If omitted, the style whose `shapes` lists this shape, or else `normal`"
    ))]
    #[serde(default)]
    pub style: String,
    /// `style` を省略したため形状に応じて自動選択されたか
    #[serde(skip)]
    pub style_by_shape: bool,
    #[schemars(description = tr!(
        "中心位置。`panel` に対する割合（左上が 0,0、右下が 1,1）",
        "Center position, relative to `panel` (0,0 is the top left and 1,1 the bottom right)"
    ))]
    pub at: [f32; 2],
    #[schemars(description = tr!(
        "サイズ [幅, 高さ]（mm）。省略すると文字量から自動計算される",
        "Size [width, height] (mm). Worked out from the text if omitted"
    ))]
    pub size: Option<[f32; 2]>,
    #[schemars(description = tr!(
        "しっぽの先端。同じコマの `keepout` の `label` または `at` と同じ基準の座標 [横, 縦]。省略するとしっぽなし",
        "Tip of the tail: a `label` in `keepout` of the same panel, or a position [horizontal, vertical] measured like `at`. No tail if omitted"
    ))]
    pub tail_to: Option<TailTo>,
    #[schemars(description = tr!(
        "しっぽの先端と `keepout` の間隔（mm）。`tail_to` に `label` を指定した場合のみ有効。省略時は対象サイズから自動算出。\nフキダシが近すぎて描画できない場合は自動で詰める",
        "Space between the tip of the tail and the `keepout` (mm). Only when `tail_to` is a `label`. Based on the size of the target if omitted.\nShortened automatically if the balloon is too close"
    ))]
    #[schemars(range(min = 0.0, max = 30.0))]
    pub tail_gap: Option<f32>,
    #[schemars(description = tr!(
        "連結先のフキダシID。同じ話者が続けて話すときに2つを一体化する。背景色と枠線は連結元のスタイルが適用される",
        "ID of the balloon to connect to. Joins the two into one when the same person keeps talking. The fill and outline come from the style of the first balloon"
    ))]
    pub connect_to: Option<String>,
    #[schemars(description = tr!(
        "コマ枠の内側のみに描画する（枠からはみ出す部分は枠線の内側でクリップされる）。連結したフキダシは先頭の指定に合わせる",
        "Draws the balloon only inside the frame (parts that stick out are clipped). Connected balloons follow the first one"
    ))]
    #[serde(default)]
    pub clip: bool,
    #[schemars(description = tr!("文字サイズの倍率", "Magnification of the text"))]
    #[serde(default = "one")]
    pub font_scale: f32,
    #[schemars(description = tr!(
        "1行の文字数上限。0で自動改行を無効化。省略時は改行のない長い文のみ自動折り返し",
        "Maximum number of characters per line. 0 turns off automatic wrapping. If omitted, only long text without line breaks is wrapped"
    ))]
    pub wrap: Option<u32>,
    #[schemars(description = tr!(
        "横書きにする（行は中央揃え）。省略時は日本語作品が縦書き、英語作品が横書き",
        "Horizontal text (centered). If omitted, Japanese projects use vertical text and English ones horizontal text"
    ))]
    #[serde(rename = "horizontal")]
    pub written_horizontal: Option<bool>,
    /// 省略時の既定値を反映した横書きフラグ
    #[serde(skip)]
    pub horizontal: bool,
    #[schemars(description = tr!(
        "文字の回転角度（度、正の値で時計回り）。`shape = \"none\"` のみ有効",
        "Rotation of the text (degrees; positive values turn clockwise). Only for `shape = \"none\"`"
    ))]
    #[serde(default)]
    #[schemars(range(min = -180.0, max = 180.0))]
    pub angle: f32,
    #[schemars(description = tr!(
        "セリフ本文。改行位置でそのまま改行される。ルビは `｜漢字《かんじ》`、強調は `**語句**`",
        "The dialogue. Line breaks are kept. Write ruby (furigana) in the style of Aozora Bunko, with the reading in `《》`, and emphasis as `**words**`"
    ))]
    pub text: String,
    #[schemars(description = tr!(
        "指定した言語版のみに表示する。省略時は日本語版・英語版の両方に表示",
        "Shows the balloon only in the edition of this language. Shown in both the Japanese and English editions if omitted"
    ))]
    pub only: Option<Language>,
    #[schemars(description = tr!(
        "英語版のセリフおよび日本語版との差分設定",
        "English text, and settings that differ from the Japanese edition"
    ))]
    pub en: Option<BalloonEdition>,
    /// 英語版で開いているときの、もとのセリフ。英語版だけのフキダシにはない
    #[serde(skip)]
    pub original: Option<String>,
    /// 英語版で開いているのに、英語のセリフがまだない。もとの言葉のまま組む
    #[serde(skip)]
    pub untranslated: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(description = tr!(
    "英語版のフキダシ。省略した項目は、日本語版と同じ",
    "Balloon in the English edition. Keys left out are the same as in the Japanese edition"
))]
pub struct BalloonEdition {
    #[schemars(description = tr!("英語のセリフ", "English text"))]
    pub text: Option<String>,
    #[schemars(description = tr!(
        "中心の位置。基準にするコマは日本語版と同じ",
        "Center position, relative to the same panel as in the Japanese edition"
    ))]
    pub at: Option<[f32; 2]>,
    #[schemars(description = tr!(
        "大きさ [幅, 高さ]（mm）。省略すると、日本語版に `size` があっても、英語のセリフの量から決める",
        "Size [width, height] (mm). If omitted, it is worked out from the English text, even if the Japanese edition has `size`"
    ))]
    pub size: Option<[f32; 2]>,
    #[schemars(description = tr!("位置の基準にするコマのID", "ID of the panel the position is relative to"))]
    pub panel: Option<String>,
    #[schemars(description = tr!("フキダシの形", "Shape of the balloon"))]
    pub shape: Option<Shape>,
    #[schemars(description = tr!("スタイル名", "Name of a style"))]
    pub style: Option<String>,
    #[schemars(description = tr!(
        "しっぽの先端。`\"\"` を指定すると、日本語版にしっぽがあっても表示しない",
        "Tip of the tail. `\"\"` removes the tail of the Japanese edition"
    ))]
    pub tail_to: Option<TailTo>,
    #[schemars(description = tr!(
        "しっぽの先端と保護領域 `keepout` の間隔（mm）",
        "Space between the tip of the tail and the protected area (`keepout`) (mm)"
    ))]
    #[schemars(range(min = 0.0, max = 30.0))]
    pub tail_gap: Option<f32>,
    #[schemars(description = tr!(
        "連結する相手のフキダシ ID。`\"\"` を指定すると、日本語版で連結していても解除する",
        "ID of the balloon to connect to. `\"\"` removes the connection of the Japanese edition"
    ))]
    pub connect_to: Option<String>,
    #[schemars(description = tr!("コマの枠の中だけに描く", "Draws the balloon only inside the frame"))]
    pub clip: Option<bool>,
    #[schemars(description = tr!("文字の倍率", "Magnification of the text"))]
    pub font_scale: Option<f32>,
    #[schemars(description = tr!(
        "1行の文字数の上限。0で自動の改行をやめる。省略すると、フキダシの形に合わせて折る",
        "Maximum number of characters per line. 0 turns off automatic wrapping. If omitted, the text wraps to fit the shape of the balloon"
    ))]
    pub wrap: Option<u32>,
    #[schemars(description = tr!("横書きにする。省略すると横書き", "Horizontal text. `true` if omitted"))]
    pub horizontal: Option<bool>,
    #[schemars(description = tr!(
        "文字を回す角度（度）。`shape = \"none\"` のときだけ使える",
        "Rotation of the text (degrees). Only for `shape = \"none\"`"
    ))]
    #[schemars(range(min = -180.0, max = 180.0))]
    pub angle: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
#[schemars(description = tr!("しっぽの先の書き方", "How the tip of the tail is written"))]
// 訳さない：英語は `EXPECTED` に書く
#[serde(untagged, expecting = "tail_to は [横, 縦] か、同じコマの keepout の label で書いてください")]
pub enum TailTo {
    #[schemars(description = tr!("コマに対する割合", "Position relative to the panel"))]
    At([f32; 2]),
    #[schemars(description = tr!(
        "同じコマの `keepout` の `label`（`continues` のコマなら、向かいのコマのもの）。その手前まで伸ばす",
        "`label` in `keepout` of the same panel (for a panel with `continues`, of the facing panel). The tail ends just short of it"
    ))]
    Keepout(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    #[schemars(description = tr!("楕円", "Ellipse"))]
    #[default]
    Ellipse,
    #[schemars(description = tr!("ナレーション用の四角", "Box for narration"))]
    Box,
    #[schemars(description = tr!("叫びのトゲ", "Spikes, for shouting"))]
    Burst,
    #[schemars(description = tr!("考えごとの雲", "Cloud, for thoughts"))]
    Cloud,
    #[schemars(description = tr!("ゆれた線。脱力や震え声", "Wavy line, for a weak or trembling voice"))]
    Wavy,
    #[schemars(description = tr!("放射状の線で囲む、ウニフラッシュ。強い驚き", "Radiating lines, for strong surprise"))]
    Flash,
    #[schemars(description = tr!("文字だけ", "Text only"))]
    None,
}

impl Shape {
    /// 原稿に書く名前
    pub fn name(self) -> &'static str {
        match self {
            Self::Ellipse => "ellipse",
            Self::Box => "box",
            Self::Burst => "burst",
            Self::Cloud => "cloud",
            Self::Wavy => "wavy",
            Self::Flash => "flash",
            Self::None => "none",
        }
    }

    /// ほかのフキダシとつなげる形か
    pub fn joins(self) -> bool {
        !matches!(self, Self::Flash | Self::None)
    }
}

fn center() -> [f32; 2] {
    [0.5, 0.5]
}
fn one() -> f32 {
    1.0
}
fn yes() -> bool {
    true
}
impl Book {
    /// フキダシに `style` を書かないときに、この形に使うスタイル
    pub fn style_for(&self, shape: Shape) -> &str {
        self.styles.iter().find(|(_, s)| s.shapes.contains(&shape)).map_or("normal", |(name, _)| name)
    }
}

/// 読み込んだ作品
#[derive(Debug, Clone)]
pub struct Project {
    pub root: PathBuf,
    pub book: Book,
}

impl Project {
    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        let path = root.join(BOOK_FILE);
        if !path.exists() {
            return Err(Error::NoProject(root.display().to_string()));
        }
        let book = parse_book(&read(&path)?, &path.display().to_string())?;
        Ok(Self { root, book })
    }

    /// 作品を、`edition` の言葉の版として開く。省略すると、もとの作品のまま
    pub fn open_as(root: impl Into<PathBuf>, edition: Option<Language>) -> Result<Self> {
        let project = Self::open(root)?;
        match edition {
            Some(language) => Ok(Self { book: project.book.edition(language)?, ..project }),
            None => Ok(project),
        }
    }

    /// 書き出し先のフォルダ。英語版は `out/en` に分け、日本語版の絵を置き換えない
    pub fn out(&self) -> PathBuf {
        let out = self.root.join("out");
        self.book.edited().map_or(out.clone(), |language| out.join(language.code()))
    }

    pub fn page_path(&self, number: u32) -> PathBuf {
        self.root.join("pages").join(format!("{number:03}.toml"))
    }

    /// `pages` にあるページ番号を小さい順に返す
    pub fn page_numbers(&self) -> Result<Vec<u32>> {
        let dir = self.root.join("pages");
        let io = |cause| Error::Io { path: dir.display().to_string(), cause };
        let mut numbers = Vec::new();
        for entry in std::fs::read_dir(&dir).map_err(io)? {
            let path = entry.map_err(io)?.path();
            if path.extension().is_some_and(|e| e == "toml")
                && let Some(n) = path.file_stem().and_then(|s| s.to_str()).and_then(|s| s.parse().ok())
            {
                numbers.push(n);
            }
        }
        numbers.sort_unstable();
        Ok(numbers)
    }

    pub fn page(&self, number: u32) -> Result<Page> {
        self.parse_page(number, &self.page_source(number)?)
    }

    /// ページの原稿を、書かれたまま返す
    pub fn page_source(&self, number: u32) -> Result<String> {
        let path = self.page_path(number);
        if path.exists() { read(&path) } else { Err(self.no_page(number)) }
    }

    /// 頼まれたページがないときのエラー
    pub fn no_page(&self, number: u32) -> Error {
        let known: Vec<_> = self.page_numbers().unwrap_or_default().iter().map(u32::to_string).collect();
        let known = if known.is_empty() { tr!("なし", "none").into() } else { known.join(", ") };
        Error::NoPage { path: self.page_path(number).display().to_string(), known }
    }

    /// ページを足し、その番号を返す。番号を省くと最後に足す。今あるページは書き換えない
    pub fn create_page(&self, number: Option<u32>, source: &str) -> Result<u32> {
        let dir = self.root.join("pages");
        let existing = if dir.exists() { self.page_numbers()? } else { vec![] };
        let number = number.unwrap_or_else(|| existing.last().map_or(1, |n| n + 1));
        if existing.contains(&number) {
            return Err(Error::PageExists(number));
        }
        if number == 0 {
            return Err(Error::Edit(
                tr!("ページ番号は1以上にしてください", "The page number must be 1 or more").into(),
            ));
        }
        self.parse_page(number, source)?;
        let path = self.page_path(number);
        let io = |cause: std::io::Error| match cause.kind() {
            // 調べたあとに、人が同じページを作った
            std::io::ErrorKind::AlreadyExists => Error::PageExists(number),
            _ => Error::Io { path: path.display().to_string(), cause },
        };
        std::fs::create_dir_all(&dir).map_err(io)?;
        let mut file = std::fs::File::create_new(&path).map_err(io)?;
        file.write_all(source.as_bytes()).map_err(io)?;
        crate::history::created(&self.root, number, source);
        Ok(number)
    }

    /// `number`ページの原稿として読む
    pub fn parse_page(&self, number: u32, source: &str) -> Result<Page> {
        let page = parse_page(source, &self.page_path(number).display().to_string(), &self.book)?;
        Ok(Page { number, ..page })
    }
}

/// 作品フォルダの外を通らない、相対パスか
pub fn inside(path: &Path) -> bool {
    path.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

pub(crate) fn read(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).map_err(|cause| {
        let path = path.display().to_string();
        match cause.kind() {
            std::io::ErrorKind::InvalidData => invalid(
                &path,
                tr!(
                    "文字コードがUTF-8ではありません。UTF-8で保存し直してください",
                    "The file is not in UTF-8. Save it again as UTF-8"
                ),
            ),
            _ => Error::Io { path, cause },
        }
    })
}

fn invalid(path: &str, message: impl Into<String>) -> Error {
    Error::Invalid { path: path.into(), message: message.into() }
}

fn parse<T: serde::de::DeserializeOwned>(source: &str, path: &str) -> Result<T> {
    toml::from_str(source).map_err(|e| Error::Syntax { path: path.into(), message: expected(e.to_string()) })
}

/// 型に書いた `expecting` の、項目の名前と英語。コンパイル時に決まる文なので、表示するときに入れ替える
const EXPECTED: [(&str, &str); 3] = [
    (
        "page_number",
        "page_number must be true or { start = 1, position = \"outer\", style = \"style name\" } (position is outer, center, inner, or hidden)",
    ),
    (
        "color",
        "color must be # and 6 hex digits, such as \"#384250\". To blend from top to bottom, write two, such as [\"#ff9a3c\", \"#ff5277\"]",
    ),
    ("tail_to", "tail_to must be [x, y] or a keepout label of the same panel"),
];

fn expected(message: String) -> String {
    if !english() {
        return message;
    }
    let lines = message.lines().map(|line| {
        let found = EXPECTED
            .iter()
            .find(|(key, _)| line.strip_prefix(key).is_some_and(|rest| rest.trim_start().starts_with('は')));
        found.map_or(line, |(_, en)| en)
    });
    lines.collect::<Vec<_>>().join("\n")
}

fn check_schema(schema: u32, path: &str) -> Result<()> {
    if schema == SCHEMA {
        return Ok(());
    }
    Err(invalid(
        path,
        trf!(
            "schema = {schema} には対応していません（この版が読めるのは {SCHEMA}）",
            "schema = {schema} is not supported (this version reads {SCHEMA})"
        ),
    ))
}

pub fn parse_book(source: &str, path: &str) -> Result<Book> {
    let mut book: Book = parse(source, path)?;
    check_schema(book.schema, path)?;
    let english = book.language == Language::En;
    let usual = if english { Direction::Ltr } else { Direction::Rtl };
    book.page.direction = book.page.written_direction.unwrap_or(usual);
    let covers = book.cover.iter().chain(book.en.iter().filter_map(|en| en.cover.as_ref()));
    if let Some(cover) = covers.into_iter().find(|c| !inside(c)) {
        let cover = cover.display();
        return Err(invalid(
            path,
            trf!(
                "cover の画像 {cover} は作品フォルダ外にあります。フォルダ内にコピーし、そこからの相対パスを指定してください",
                "The cover image {cover} is outside the project folder. Copy it into the folder and write its path relative to that folder"
            ),
        ));
    }
    let p = &book.page;
    let area = [p.size[0] - p.margin.left - p.margin.right, p.size[1] - p.margin.top - p.margin.bottom];
    let lengths = [p.bleed, p.border, p.gutter.rows, p.gutter.panels];
    if !area.iter().all(|v| v.is_finite() && *v > 0.0) || !lengths.iter().all(|v| v.is_finite() && *v >= 0.0) {
        return Err(invalid(
            path,
            tr!(
                "page の寸法が正しくありません（余白を引いた残りが正、他は0以上）",
                "The sizes in page are not valid (the space inside the margins must be more than 0, and the other values 0 or more)"
            ),
        ));
    }
    if p.size.iter().any(|v| *v > 1200.0) {
        return Err(invalid(
            path,
            tr!("page.size が大きすぎます（単位はmm、上限1200）", "page.size is too large (in mm, up to 1200)"),
        ));
    }
    check_styles(&book, path)?;
    book.styles.entry("normal".into()).or_insert_with(|| match book.language {
        Language::Ja => Style::plain("antique", 20.0),
        Language::En => Style { line_height: 1.15, uppercase: true, ..Style::plain("comic", 14.0) },
    });
    if let Some(style) = book.page.page_number.as_ref().and_then(PageNumber::setup).and_then(|n| n.style)
        && !book.styles.contains_key(&style)
    {
        return Err(invalid(
            path,
            trf!(
                "page.page_number: スタイル「{style}」がありません（{}）",
                "page.page_number: style \"{style}\" does not exist ({})",
                known_styles(&book)
            ),
        ));
    }
    if let Some(en) = &book.en {
        if book.language == Language::En {
            return Err(invalid(
                path,
                tr!(
                    "作品の言語が英語のため、英語版設定 [en] は不要です。[en] を削除してください",
                    "The project is already in English, so the English edition settings [en] are not needed. Remove [en]"
                ),
            ));
        }
        if let Some(name) = en.styles.keys().find(|name| !book.styles.contains_key(*name)) {
            return Err(invalid(
                path,
                trf!(
                    "en.styles.{name}: スタイル「{name}」がありません（{}）",
                    "en.styles.{name}: style \"{name}\" does not exist ({})",
                    known_styles(&book)
                ),
            ));
        }
        check_styles(&book.edition(Language::En)?, &trf!("{path} の [en]", "[en] in {path}"))?;
    }
    Ok(book)
}

fn check_styles(book: &Book, path: &str) -> Result<()> {
    for (name, s) in &book.styles {
        if !(s.size.is_finite() && s.size > 0.0 && s.line_height.is_finite() && s.line_height > 0.0) {
            return Err(invalid(
                path,
                trf!(
                    "styles.{name}: size と line_height は正の数にしてください",
                    "styles.{name}: size and line_height must be more than 0"
                ),
            ));
        }
        if !(s.outline.is_finite() && s.outline >= 0.0) {
            return Err(invalid(
                path,
                trf!(
                    "styles.{name}: outline は0以上の数（mm）にしてください",
                    "styles.{name}: outline must be 0 or more (mm)"
                ),
            ));
        }
        let [across, down] = s.padding.unwrap_or_default();
        let widths = [s.outer_outline, s.border_width, s.corner_radius, s.double_border, across, down];
        if !widths.iter().all(|v| v.is_finite() && *v >= 0.0) {
            return Err(invalid(
                path,
                trf!(
                    "styles.{name}: outer_outline、border_width、corner_radius、double_border、padding は0以上の数（mm）にしてください",
                    "styles.{name}: outer_outline, border_width, corner_radius, double_border, and padding must be 0 or more (mm)"
                ),
            ));
        }
        let shadows = [s.shadow, s.balloon_shadow];
        let shades = [Some(s.fill_opacity), s.shadow.map(|s| s.opacity), s.balloon_shadow.map(|s| s.opacity)];
        if !shades.iter().flatten().all(|v| (0.0..=1.0).contains(v)) {
            return Err(invalid(
                path,
                trf!(
                    "styles.{name}: fill_opacity と影の opacity は0〜1の数にしてください",
                    "styles.{name}: fill_opacity and opacity of the shadow must be from 0 to 1"
                ),
            ));
        }
        if shadows.iter().flatten().any(|s| !s.offset.iter().all(|v| v.is_finite())) {
            return Err(invalid(
                path,
                trf!(
                    "styles.{name}: 影の offset は数（mm）を2つ書いてください",
                    "styles.{name}: offset of the shadow must be two numbers (mm)"
                ),
            ));
        }
        if !(-0.5..=3.0).contains(&s.letter_spacing) {
            return Err(invalid(
                path,
                trf!(
                    "styles.{name}: letter_spacing は-0.5〜3の数にしてください",
                    "styles.{name}: letter_spacing must be from -0.5 to 3"
                ),
            ));
        }
        for (part, face) in [("kanji", &s.kanji), ("kana", &s.kana), ("emphasis", &s.emphasis)] {
            if face.as_ref().is_some_and(|f| !(f.scale.is_finite() && f.scale > 0.0 && f.shift.is_finite())) {
                return Err(invalid(
                    path,
                    trf!(
                        "styles.{name}.{part}: scale は正の数、shift は数にしてください",
                        "styles.{name}.{part}: scale must be more than 0, and shift must be a number"
                    ),
                ));
            }
        }
    }
    let mut taken: Vec<(Shape, &str)> = vec![];
    for (name, shape) in book.styles.iter().flat_map(|(name, s)| s.shapes.iter().map(move |shape| (name, *shape))) {
        if let Some((_, other)) = taken.iter().find(|t| t.0 == shape) {
            let shape = shape.name();
            return Err(invalid(
                path,
                trf!(
                    "styles.{other} と styles.{name} の shapes に同じ形「{shape}」が重複しています。1つの形に割り当てられるスタイルは1つだけのため、片方から削除してください",
                    "The shape \"{shape}\" is in shapes of both styles.{other} and styles.{name}. Only one style can be used for a shape, so remove it from one of them"
                ),
            ));
        }
        taken.push((shape, name));
    }
    Ok(())
}

fn known_styles(book: &Book) -> String {
    trf!(
        "使用可能なスタイル: {}",
        "available styles: {}",
        book.styles.keys().map(String::as_str).collect::<Vec<_>>().join(", ")
    )
}

/// ページの原稿に書かれた、別の所に書く項目の案内
fn misplaced(message: &str) -> Option<String> {
    if message.contains("unknown variant `double`") {
        return Some(trf!(
            "二重線は shape ではなく、{BOOK_FILE} の [styles.<名前>] に double_border = 1.0 のように指定します。どの形でも使用できます",
            "A double border is not a shape. Set it in [styles.<name>] of {BOOK_FILE}, such as double_border = 1.0. It can be used with any shape"
        ));
    }
    const STYLE: [&str; 17] = [
        "color",
        "outline",
        "outline_color",
        "outer_outline",
        "outer_outline_color",
        "shadow",
        "letter_spacing",
        "fill_color",
        "fill_opacity",
        "border_color",
        "border_width",
        "corner_radius",
        "padding",
        "double_border",
        "balloon_shadow",
        "line_height",
        "font",
    ];
    let key = message.split_once("unknown field `")?.1.split_once('`')?.0;
    if STYLE.contains(&key) {
        return Some(trf!(
            "{key} は {BOOK_FILE} の [styles.<名前>] に記述する項目です。フキダシには style = \"<名前>\" を指定してください",
            "{key} belongs in [styles.<name>] of {BOOK_FILE}. On the balloon, set style = \"<name>\""
        ));
    }
    match key {
        "gap_below" | "gap_between" => {
            return Some(trf!(
                "{key} は layout.rows の各段の中に記述してください",
                "Write {key} inside each row of layout.rows"
            ));
        }
        "gutter" => {
            return Some(trf!(
                "gutter は [layout] または {BOOK_FILE} の [page] に記述してください。特定の箇所だけ変える場合は、段に gap_below または gap_between を指定します",
                "Write gutter in [layout], or in [page] of {BOOK_FILE}. To change only one place, set gap_below or gap_between on the row"
            ));
        }
        _ => {}
    }
    ["background_color", "page_number", "chapter"]
        .contains(&key)
        .then(|| trf!("{key} は [layout] に書いてください", "Write {key} in [layout]"))
}

/// `b` を `to` につなげない理由
fn unjoinable(balloons: &[Balloon], b: &Balloon, to: &str) -> Option<String> {
    let find = |id: &str| balloons.iter().find(|o| o.id == id);
    let Some(other) = find(to) else {
        return Some(trf!(
            "connect_to で指定されたフキダシ「{to}」が見つかりません。connect_to を削除するか修正してください",
            "the balloon \"{to}\", set in connect_to, was not found. Remove or correct connect_to"
        ));
    };
    if let Some(wrong) = [b, other].into_iter().find(|o| !o.shape.joins()) {
        return Some(trf!(
            "「{}」は shape = \"{}\" のため connect_to で連結できません。shape を変更するか connect_to を削除してください",
            "\"{}\" cannot be connected with connect_to, because it has shape = \"{}\". Change shape or remove connect_to",
            wrong.id,
            wrong.shape.name()
        ));
    }
    // 相手をたどって、自分に戻ってこないか
    let mut next = Some(other);
    for _ in 0..balloons.len() {
        match next {
            Some(o) if o.id == b.id => {
                return Some(trf!(
                    "connect_to が「{to}」との間で循環しています。後から話す側のみに指定してください",
                    "connect_to forms a loop with \"{to}\". Set it only on the balloon that speaks later"
                ));
            }
            Some(o) => next = o.connect_to.as_deref().and_then(find),
            None => break,
        }
    }
    None
}

/// 段の書き間違い。`within` は、どこの段かを表す言葉
fn check_rows<'a>(
    page: &Page,
    rows: &'a [Row],
    within: &str,
    placed: &mut HashSet<&'a str>,
) -> std::result::Result<(), String> {
    let positive = |v: &f32| v.is_finite() && *v > 0.0;
    for (i, row) in rows.iter().enumerate() {
        let at = trf!("{within}{}段目", "{within}row {}", i + 1);
        let count = row.panels.len();
        if !positive(&row.height) || count == 0 {
            return Err(trf!(
                "{at}: height は正の数、panels は1つ以上にしてください",
                "{at}: height must be more than 0, and panels needs at least one item"
            ));
        }
        if row.widths.as_ref().is_some_and(|w| w.len() != count || !w.iter().all(positive)) {
            return Err(trf!(
                "{at}: widths はコマと同じ数（{count}個）の正の数にしてください",
                "{at}: widths must have one number more than 0 for each panel ({count})"
            ));
        }
        for (key, list) in [("lean", &row.lean), ("gap_between", &row.gap_between)] {
            if list.len() >= count {
                return Err(trf!(
                    "{at}: {key} はコマの境界の数（{}個）までです",
                    "{at}: {key} can have at most one value for each border between panels ({})",
                    count - 1
                ));
            }
        }
        if !row.gap_below.iter().chain(&row.gap_between).all(|v| v.is_finite() && *v >= 0.0) {
            return Err(trf!(
                "{at}: gap_below と gap_between は0以上の数（mm）にしてください",
                "{at}: gap_below and gap_between must be 0 or more (mm)"
            ));
        }
        for (k, cell) in row.panels.iter().enumerate() {
            match cell {
                Cell::Panel(id) if !page.panels.iter().any(|p| p.id == *id) => {
                    return Err(trf!(
                        "{at}: コマ「{id}」の [[panel]] がありません",
                        "{at}: there is no [[panel]] for panel \"{id}\""
                    ));
                }
                Cell::Panel(id) if !placed.insert(id) => {
                    return Err(trf!("{at}: コマ「{id}」が2回出てきます", "{at}: panel \"{id}\" appears twice"));
                }
                Cell::Panel(_) => {}
                Cell::Rows(stack) if stack.rows.is_empty() => {
                    return Err(trf!(
                        "{at}の{}番目: 入れ子の rows に1つ以上の段を記述してください",
                        "{at}, item {}: the nested rows needs at least one row",
                        k + 1
                    ));
                }
                Cell::Rows(stack) => {
                    check_rows(page, &stack.rows, &trf!("{at}の{}番目の中の", "{at}, item {}, ", k + 1), placed)?
                }
            }
        }
    }
    Ok(())
}

pub fn parse_page(source: &str, path: &str, book: &Book) -> Result<Page> {
    let mut page: Page = parse(source, path).map_err(|e| match e {
        Error::Syntax { path, message } => match misplaced(&message) {
            Some(hint) => Error::Syntax { path, message: format!("{}\n{hint}", message.trim_end()) },
            None => Error::Syntax { path, message },
        },
        e => e,
    })?;
    check_schema(page.schema, path)?;

    crate::edition::translate(&mut page, book);
    for b in page.balloons.iter_mut().filter(|b| b.style.is_empty()) {
        (b.style, b.style_by_shape) = (book.style_for(b.shape).into(), true);
    }
    for b in &mut page.balloons {
        b.horizontal = b.written_horizontal.unwrap_or(book.of(b).language == Language::En);
    }

    let mut ids = HashSet::new();
    for id in page.panels.iter().map(|p| &p.id).chain(page.balloons.iter().map(|b| &b.id)) {
        if !ids.insert(id) {
            return Err(invalid(path, trf!("ID「{id}」が重複しています", "The ID \"{id}\" is used more than once")));
        }
    }

    let positive = |v: &f32| v.is_finite() && *v > 0.0;
    let setup = &book.page;
    let usable = setup.size[1] - setup.margin.top - setup.margin.bottom;
    if !(0.0..usable).contains(&page.layout.top) {
        return Err(invalid(
            path,
            trf!(
                "layout.top は0以上かつ{usable}mm未満の数値を指定してください",
                "layout.top must be 0 or more and less than {usable} mm"
            ),
        ));
    }
    let gutter = page.layout.gutter(setup);
    if ![gutter.rows, gutter.panels].iter().all(|v| v.is_finite() && *v >= 0.0) {
        return Err(invalid(
            path,
            tr!(
                "layout.gutter の rows と panels は0以上の数値（mm）を指定してください",
                "rows and panels of layout.gutter must be 0 or more (mm)"
            ),
        ));
    }
    let mut placed = HashSet::new();
    check_rows(&page, &page.layout.rows, tr!("layout.rows の", "layout.rows, "), &mut placed)
        .map_err(|e| invalid(path, e))?;
    for p in &page.panels {
        match &p.polygon {
            Some(_) if placed.contains(p.id.as_str()) => {
                return Err(invalid(
                    path,
                    trf!(
                        "コマ「{}」: polygon を使うコマは layout から外してください",
                        "Panel \"{}\": remove a panel that uses polygon from layout",
                        p.id
                    ),
                ));
            }
            Some(points) if points.len() < 3 => {
                return Err(invalid(
                    path,
                    trf!(
                        "コマ「{}」: polygon には3つ以上の頂点が必要です",
                        "Panel \"{}\": polygon needs at least 3 points",
                        p.id
                    ),
                ));
            }
            None if !placed.contains(p.id.as_str()) => {
                return Err(invalid(
                    path,
                    trf!("コマ「{}」が layout.rows にありません", "Panel \"{}\" is not in layout.rows", p.id),
                ));
            }
            _ => {}
        }
        if !(p.zoom.is_finite() && p.zoom >= 1.0) {
            return Err(invalid(
                path,
                trf!(
                    "コマ「{}」: zoom は1以上にしてください（1でコマをちょうど覆う）",
                    "Panel \"{}\": zoom must be 1 or more (at 1, the image just covers the panel)",
                    p.id
                ),
            ));
        }
        let own = [
            ("image", p.image.is_some()),
            ("focus", p.focus != center()),
            ("zoom", p.zoom != one()),
            ("flip", p.flip),
            ("keepout", !p.keepout.is_empty()),
        ];
        if p.continues.is_some()
            && let Some((key, _)) = own.iter().find(|(_, written)| *written)
        {
            return Err(invalid(
                path,
                trf!(
                    "コマ「{}」: continues のコマには {key} を書けません。向かいのページのコマに書いてください",
                    "Panel \"{}\": a panel with continues cannot have {key}. Write it on the panel of the facing page",
                    p.id
                ),
            ));
        }
        if p.image.as_ref().is_some_and(|i| i.as_os_str().is_empty()) {
            return Err(invalid(path, trf!("コマ「{}」: image が空です", "Panel \"{}\": image is empty", p.id)));
        }
        if let Some(c) = &p.cutout {
            let wrong = |what: &str| {
                Err(invalid(path, trf!("コマ「{}」の cutout: {what}", "cutout of panel \"{}\": {what}", p.id)))
            };
            if c.image.as_os_str().is_empty() {
                return wrong(tr!("image が空です", "image is empty"));
            }
            if c.at.is_some_and(|at| !at.iter().all(|v| v.is_finite())) {
                return wrong(tr!("at は数を2つ書いてください", "at must be two numbers"));
            }
            if c.height.is_some_and(|h| !(0.01..=20.0).contains(&h)) {
                return wrong(tr!(
                    "height は0.01〜20の数にしてください（1でコマと同じ高さ）",
                    "height must be from 0.01 to 20 (1 is the height of the panel)"
                ));
            }
            if c.pick.is_some_and(|at| !at.iter().all(|v| (0.0..=1.0).contains(v))) {
                return wrong(tr!("pick は0〜1の数を2つ書いてください", "pick must be two numbers from 0 to 1"));
            }
        }
    }
    for b in &page.balloons {
        let panel = page.panels.iter().find(|p| p.id == b.panel);
        if panel.is_none() && b.panel == HEADER && setup.margin.top + page.layout.top <= 0.0 {
            return Err(invalid(
                path,
                trf!(
                    "フキダシ「{}」: コマの上部に空きがありません。[layout] に top = 13 などを指定して余白を確保してください",
                    "Balloon \"{}\": there is no space above the panels. Make space with top in [layout], such as top = 13",
                    b.id
                ),
            ));
        }
        if panel.is_none() && ![WHOLE_PAGE, HEADER].contains(&b.panel.as_str()) {
            return Err(invalid(
                path,
                trf!(
                    "フキダシ「{}」: コマ「{}」が見つかりません。コマ上部を基準にする場合は \"{HEADER}\"、ページ全体の場合は \"{WHOLE_PAGE}\" を指定してください",
                    "Balloon \"{}\": panel \"{}\" was not found. Use \"{HEADER}\" for the space above the panels, or \"{WHOLE_PAGE}\" for the whole page",
                    b.id,
                    b.panel
                ),
            ));
        }
        if b.clip && panel.is_none() {
            return Err(invalid(
                path,
                trf!(
                    "フキダシ「{}」: clip はコマ内のフキダシのみ使用できます。clip を削除するか、panel にコマのIDを指定してください",
                    "Balloon \"{}\": clip can only be used for a balloon in a panel. Remove clip, or set panel to a panel ID",
                    b.id
                ),
            ));
        }
        if !(-180.0..=180.0).contains(&b.angle) {
            return Err(invalid(
                path,
                trf!(
                    "フキダシ「{}」: angle は-180〜180の数（度）にしてください",
                    "Balloon \"{}\": angle must be from -180 to 180 (degrees)",
                    b.id
                ),
            ));
        }
        if b.angle != 0.0 && b.shape != Shape::None {
            return Err(invalid(
                path,
                trf!(
                    "フキダシ「{}」: angle は shape = \"none\"（文字のみ）の場合のみ使用できます",
                    "Balloon \"{}\": angle can only be used with shape = \"none\" (text only)",
                    b.id
                ),
            ));
        }
        if let Some(problem) = b.connect_to.as_ref().and_then(|to| unjoinable(&page.balloons, b, to)) {
            return Err(invalid(path, trf!("フキダシ「{}」: {problem}", "Balloon \"{}\": {problem}", b.id)));
        }
        // 向かいのページの絵にある名前は、ここでは分からない
        if let Some(TailTo::Keepout(label)) = &b.tail_to
            && panel.is_none_or(|p| p.continues.is_none())
        {
            let known: Vec<_> = panel.iter().flat_map(|p| p.keepouts()).map(|k| k.label.as_str()).collect();
            let problem = match known.iter().filter(|k| *k == label).count() {
                1 => None,
                0 if known.is_empty() => Some(
                    tr!("見つかりません（keepout が定義されていません）", "was not found (no keepout is defined)")
                        .into(),
                ),
                0 => Some(trf!("見つかりません（使用可能: {}）", "was not found (available: {})", known.join(", "))),
                _ => Some(
                    tr!(
                        "重複しています。label を別の名前にしてください",
                        "is used more than once. Give label another name"
                    )
                    .into(),
                ),
            };
            if let Some(problem) = problem {
                return Err(invalid(
                    path,
                    trf!(
                        "フキダシ「{}」: tail_to の指す keepout「{label}」が「{}」に{problem}",
                        "Balloon \"{}\": in \"{}\", the keepout \"{label}\" set in tail_to {problem}",
                        b.id,
                        b.panel
                    ),
                ));
            }
        }
        if !book.styles.contains_key(&b.style) {
            return Err(invalid(
                path,
                trf!(
                    "フキダシ「{}」: スタイル「{}」がありません（{}）",
                    "Balloon \"{}\": style \"{}\" does not exist ({})",
                    b.id,
                    b.style,
                    known_styles(book)
                ),
            ));
        }
        if b.tail_gap.is_some_and(|gap| !(0.0..=30.0).contains(&gap)) {
            return Err(invalid(
                path,
                trf!(
                    "フキダシ「{}」: tail_gap は0〜30の数（mm）にしてください",
                    "Balloon \"{}\": tail_gap must be from 0 to 30 (mm)",
                    b.id
                ),
            ));
        }
        if !positive(&b.font_scale) || b.size.is_some_and(|s| !s.iter().all(positive)) {
            return Err(invalid(
                path,
                trf!(
                    "フキダシ「{}」: size と font_scale は正の数にしてください",
                    "Balloon \"{}\": size and font_scale must be more than 0",
                    b.id
                ),
            ));
        }
    }
    crate::edition::hide(&mut page, book);
    Ok(page)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book() -> Book {
        parse_book("schema = 1", "komagumi.toml").unwrap()
    }

    fn error(source: &str) -> String {
        parse_page(source, "pages/001.toml", &book()).unwrap_err().to_string()
    }

    const ONE: &str = "schema = 1\n[layout]\nrows = [{ height = 1, panels = [\"p1\"] }]\n[[panel]]\nid = \"p1\"\n";

    #[test]
    fn defaults_are_b5() {
        assert_eq!(book().page.size, [182.0, 257.0]);
        assert_eq!(book().styles["normal"].font, "antique");
    }

    #[test]
    fn unknown_key_is_reported_with_its_line() {
        let e = error(&format!("{ONE}imege = \"a.png\"\n"));
        assert!(e.contains("line 6") && e.contains("imege"), "{e}");
    }

    #[test]
    fn broken_references_name_the_id() {
        assert!(error(&ONE.replace("[\"p1\"]", "[\"p1\", \"p9\"]")).contains("p9"));
        assert!(
            error(&format!("{ONE}[[balloon]]\nid = \"b1\"\npanel = \"p7\"\nat = [0, 0]\ntext = \"a\"\n"))
                .contains("p7")
        );
        assert!(error(&format!("{ONE}[[panel]]\nid = \"p2\"\n")).contains("p2"));
        assert!(error(&format!("{ONE}[[panel]]\nid = \"p1\"\n")).contains("重複"));
    }

    #[test]
    fn mistakes_in_stacked_rows_are_pointed_out() {
        let nested = |inner: &str| ONE.replace("[\"p1\"]", &format!("[\"p1\", {inner}]"));
        for (inner, expected) in [
            ("{ rows = [{ height = 1, panels = [\"p9\"] }] }", "1段目の2番目の中の1段目: コマ「p9」"),
            ("{ rows = [{ height = 1, panels = [\"p1\"] }] }", "「p1」が2回"),
            ("{ rows = [] }", "1つ以上の段"),
            ("{ rows = [{ height = 0, panels = [\"p1\"] }] }", "height は正の数"),
            ("{ rows = [{ panels = [\"p1\"] }] }", "height"),
            ("{ row = [] }", "unknown field `row`"),
            ("[\"p2\", \"p3\"]", "{ rows = [...] }"),
            ("2", "{ rows = [...] }"),
        ] {
            let e = error(&nested(inner));
            assert!(e.contains(expected), "{inner}: {e}");
        }
    }

    #[test]
    fn tail_to_takes_a_place_or_a_keepout() {
        let page = |keepout: &str, tail: &str| {
            format!(
                "{ONE}{keepout}\n[[balloon]]\nid = \"b1\"\npanel = \"p1\"\nat = [0, 0]\ntail_to = {tail}\ntext = \"a\"\n"
            )
        };
        let face = "{ label = \"顔\", rect = [0.4, 0.4, 0.2, 0.2] }";
        let one = format!("keepout = [{face}]");
        let read = |tail| parse_page(&page(&one, tail), "p", &book()).unwrap().balloons[0].tail_to.clone();
        assert_eq!(read("[1, 0.5]"), Some(TailTo::At([1.0, 0.5])));
        assert_eq!(read("\"顔\""), Some(TailTo::Keepout("顔".into())));

        let e = error(&page(&one, "\"手\""));
        assert!(e.contains("b1") && e.contains("「手」") && e.contains("使用可能: 顔"), "{e}");
        assert!(error(&page("", "\"顔\"")).contains("keepout が定義されていません"));
        assert!(error(&page(&format!("keepout = [{face}, {face}]"), "\"顔\"")).contains("重複しています"));
        let e = error(&page(&one, "0.5"));
        assert!(e.contains("line 11") && e.contains("keepout の label"), "{e}");
    }

    #[test]
    fn outline_must_not_be_negative() {
        let style = |v| format!("schema = 1\n[styles.sfx]\nfont = \"gothic\"\nsize = 40\noutline = {v}\n");
        assert_eq!(parse_book(&style("0.8"), "b").unwrap().styles["sfx"].outline, 0.8);
        assert!(parse_book(&style("-1"), "b").unwrap_err().to_string().contains("styles.sfx: outline"));
    }

    #[test]
    fn colors_are_written_in_hex() {
        let read = |c: &str| parse_book(&format!("schema = 1\n[page]\nborder_color = \"{c}\"\n"), "b");
        assert_eq!(read("#384250").unwrap().page.border_color, Color([0x38, 0x42, 0x50]));
        assert_eq!(read("#0Af").unwrap().page.border_color, Color([0, 0xAA, 0xFF]));
        for wrong in ["384250", "#38425", "#gggggg", "blue", ""] {
            assert!(read(wrong).unwrap_err().to_string().contains("#384250"), "{wrong}");
        }
    }

    #[test]
    fn balloon_looks_are_written_in_styles() {
        let style = |rest: &str| format!("schema = 1\n[styles.x]\nfont = \"gothic\"\nsize = 20\n{rest}\n");
        let read = |rest: &str| parse_book(&style(rest), "b").map(|b| b.styles["x"].clone());
        let x = read("fill_color = \"#d8f2ea\"\ncorner_radius = 6\nshadow = { opacity = 0.5 }").unwrap();
        assert_eq!((x.fill_color, x.corner_radius, x.border_width), (Color([0xd8, 0xf2, 0xea]), 6.0, 0.5));
        assert_eq!(x.shadow, Some(Shadow { opacity: 0.5, ..Shadow::default() }));
        for (wrong, word) in [
            ("corner_radius = -1", "corner_radius"),
            ("fill_opacity = 1.5", "fill_opacity"),
            ("shadow = { opacity = 2 }", "opacity"),
            ("letter_spacing = -1", "letter_spacing"),
            ("padding = [3, -1]", "padding"),
            ("double_border = -1", "double_border"),
            ("balloon_shadow = { opacity = 2 }", "opacity"),
        ] {
            assert!(read(wrong).unwrap_err().to_string().contains(word), "{wrong}");
        }
        // フキダシに直接書いたときは、書く場所を教える
        let e = error(&format!(
            "{ONE}[[balloon]]\nid = \"b\"\npanel = \"p1\"\nat = [0, 0]\ntext = \"a\"\nfill_color = \"#fff\"\n"
        ));
        assert!(e.contains("styles.<名前>") && e.contains("style = "), "{e}");
        assert!(error(&format!("background_color = \"#000\"\n{ONE}")).contains("[layout]"));
    }

    #[test]
    fn text_can_change_its_color_from_top_to_bottom() {
        let read = |color: &str| {
            let book = format!("schema = 1\n[styles.x]\nfont = \"gothic\"\nsize = 20\ncolor = {color}\n");
            parse_book(&book, "b").map(|b| b.styles["x"].color)
        };
        assert_eq!(read("\"#fff\"").unwrap(), TextColor::Plain(Color::WHITE));
        assert_eq!(read("[\"#fff\", \"#000\"]").unwrap(), TextColor::Gradient([Color::WHITE, Color::BLACK]));
        for wrong in ["\"red\"", "[\"#fff\"]", "[\"#fff\", \"red\"]", "3"] {
            assert!(read(wrong).unwrap_err().to_string().contains("#ff9a3c"), "{wrong}");
        }
    }

    #[test]
    fn balloons_can_be_joined() {
        let page = |links: [&str; 3], shape: &str| {
            let balloon = |(i, to): (usize, &str)| {
                let to = if to.is_empty() { String::new() } else { format!("connect_to = \"{to}\"\n") };
                format!("[[balloon]]\nid = \"b{i}\"\npanel = \"p1\"\nat = [0, 0]\ntext = \"a\"\n{to}")
            };
            let all: String = links.into_iter().enumerate().map(balloon).collect();
            format!("{ONE}{all}shape = \"{shape}\"\n")
        };
        for links in [["", "b0", "b1"], ["b1", "b2", ""], ["", "b0", "b0"]] {
            parse_page(&page(links, "box"), "p", &book()).unwrap();
        }
        assert!(error(&page(["", "b7", ""], "box")).contains("「b7」が見つかりません"));
        for links in [["b0", "", ""], ["b1", "b0", ""], ["b1", "b2", "b0"]] {
            assert!(error(&page(links, "box")).contains("循環して"), "{links:?}");
        }
        for shape in ["none", "flash"] {
            assert!(error(&page(["b2", "", ""], shape)).contains(shape));
        }
        // 二重の線は形ではないので、書く場所を教える
        assert!(error(&page(["", "", ""], "double")).contains("double_border"));
    }

    #[test]
    fn page_numbers_are_written_simply_or_in_detail() {
        let read = |value: &str| parse_book(&format!("schema = 1\n[page]\npage_number = {value}\n"), "b");
        let setup = |value: &str| read(value).unwrap().page.page_number.unwrap().setup();
        assert!(setup("false").is_none());
        assert_eq!(setup("true").unwrap().position, NumberPosition::Outer);
        assert_eq!(setup("{ start = 3, position = \"center\" }").unwrap().start, 3);
        assert!(read("{ position = \"top\" }").unwrap_err().to_string().contains("center"));
        assert!(read("{ style = \"none\" }").unwrap_err().to_string().contains("使用可能"));
    }

    #[test]
    fn titles_can_stand_on_the_page_itself() {
        let title = |rest: &str| {
            format!("{ONE}[[balloon]]\nid = \"t\"\npanel = \"page\"\nat = [0.5, 0.05]\ntext = \"題\"\n{rest}")
        };
        assert_eq!(parse_page(&title("horizontal = true\n"), "p", &book()).unwrap().balloons[0].panel, WHOLE_PAGE);
        assert!(error(&title("tail_to = \"顔\"\n")).contains("keepout"));
        assert!(error(&title("angle = 10\n")).contains("none"));
        assert!(error(&title("shape = \"none\"\nangle = 200\n")).contains("180"));
        assert!(error(&title("clip = true\n")).contains("clip を削除するか"));
        assert!(error(&ONE.replace("[layout]", "[layout]\ntop = 229")).contains("layout.top"));
        assert!(error(&ONE.replace("[layout]", "[layout]\ntop = -1")).contains("layout.top"));
    }

    #[test]
    fn newer_schema_is_refused() {
        assert!(error("schema = 2").contains("対応していません"));
    }
}
