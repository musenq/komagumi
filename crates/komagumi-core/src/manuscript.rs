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
use crate::scene::{Color, Shadow};
use crate::{Error, Result};

pub const SCHEMA: u32 = 1;
pub const BOOK_FILE: &str = "komagumi.toml";
/// フキダシの `panel` に書くと、コマではなくページ全体を基準にする。同じIDのコマがあれば、コマのほうになる
pub const WHOLE_PAGE: &str = "page";
/// フキダシの `panel` に書くと、1段目のコマより上（紙の上の端から、余白と `layout.top` を足した所まで）を基準にする
pub const HEADER: &str = "header";

/// `komagumi.toml`：作品全体の設定
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Book {
    /// 原稿形式の版。今は 1
    #[schemars(extend("const" = SCHEMA))]
    pub schema: u32,
    /// 作品名。PDFと電子書籍の題名になる
    #[serde(default)]
    pub title: String,
    /// 作品の言葉。`ja` は日本語、`en` は英語。`en` では、横書き、左から右への読む向き、英語の書体と行の分け方が、初めの値になる
    #[serde(default)]
    pub language: Language,
    /// 作者の名前。`["原作の人", "作画の人"]` のように、何人でも書ける。PDFと電子書籍に入る
    #[serde(default)]
    pub authors: Vec<String>,
    /// 電子書籍の表紙の絵。作品フォルダからの相対パス。省略すると、見開きにならない1ページ目が表紙になる
    pub cover: Option<PathBuf>,
    /// 判型と余白。長さはmm
    #[serde(default)]
    pub page: PageSetup,
    /// 書体スタイル。フキダシの `style` で名前を指定する。`normal` は、書かなくても使える
    #[serde(default)]
    pub styles: BTreeMap<String, Style>,
    /// 日本語の作品の英語版。題名と書体など、日本語版と違う所だけを書く。セリフは、ページのフキダシの `en` に書く
    pub en: Option<BookEdition>,
    /// 英語版として開いているときの、もとの作品
    #[serde(skip)]
    pub original: Option<Arc<Book>>,
}

/// 英語版の、作品全体の設定。省略した項目は、日本語版と同じ
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BookEdition {
    /// 英語版の作品名
    pub title: Option<String>,
    /// 英語版の作者の名前
    pub authors: Option<Vec<String>>,
    /// 英語版の電子書籍の表紙の絵
    pub cover: Option<PathBuf>,
    /// 英語版の文字。`[en.styles.normal]` のように、日本語版のスタイルの名前で書く。色や線は日本語版と同じになる
    #[serde(default)]
    pub styles: BTreeMap<String, StyleEdition>,
}

/// 英語版の書体スタイル。省略すると、日本語版のスタイルから決める
#[derive(Debug, Clone, Default, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StyleEdition {
    /// 書体。省略すると、日本語版が gothic なら bangers、ほかは comic
    pub font: Option<String>,
    /// 文字の大きさ（級）。省略すると、日本語版の0.7倍。12級より小さくはしない
    pub size: Option<f32>,
    /// 行送り。省略すると1.15
    pub line_height: Option<f32>,
    /// 字間に足す長さ（文字の大きさに対する割合）。省略すると0
    #[schemars(range(min = -0.5, max = 3.0))]
    pub letter_spacing: Option<f32>,
    /// 英字を全部大文字で出す。省略すると `true`
    pub uppercase: Option<bool>,
    /// `**言葉**` と書いて強調した所の書体や大きさ。省略すると斜体
    pub emphasis: Option<FacePart>,
}

/// 作品の言葉
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    /// 日本語
    #[default]
    Ja,
    /// 英語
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
    /// 仕上がり寸法 [幅, 高さ]（mm）
    pub size: [f32; 2],
    /// 塗り足し（mm）
    pub bleed: f32,
    /// コマを置く範囲までの余白（mm）
    pub margin: Margin,
    /// コマとコマの間隔（mm）
    pub gutter: Gutter,
    /// 枠線の太さ（mm）
    pub border: f32,
    /// コマの枠線の色。`"#384250"` のように書く
    pub border_color: Color,
    /// フキダシの線の色。省略すると `border_color` と同じ
    pub balloon_border_color: Option<Color>,
    /// 紙の色。絵のないコマと、絵の透明な所にも出る。ページごとに変えるときは、ページの `[layout]` に書く
    pub background_color: Color,
    /// ページ番号（ノンブル）を下の余白に入れる。`true` か、`{ start = 1, position = "outer" }` のように書く
    pub page_number: Option<PageNumber>,
    /// 1ページ目を、見開きの左右どちらに置くか。省略すると、1ページ目が1人で始まる冊子の置き方
    /// （右から読むなら `left`、左から読むなら `right`）
    pub first_side: Option<Side>,
    /// 読む向き。`rtl` は右から左、`ltr` は左から右。省略すると、日本語の作品は `rtl`、英語の作品は `ltr`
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

/// 見開きの左右
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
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

/// ページ番号の書き方
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(
    untagged,
    expecting = "page_number は true か、{ start = 1, position = \"outer\", style = \"スタイル名\" } の形で書いてください（position は outer、center、inner、hidden のどれか）"
)]
pub enum PageNumber {
    /// 標準の置き方で入れるか
    Simple(bool),
    /// 置き方を決めて入れる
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
    /// `pages/001.toml` に入れる番号
    pub start: u32,
    /// 置く所。どれも下の余白
    pub position: NumberPosition,
    /// 書体スタイルの名前。省略すると、紙の色に合わせた黒か白の、12級の文字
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
    /// 見開きの外側
    Outer,
    /// 中央
    Center,
    /// 見開きの内側（とじる側）
    Inner,
    /// 隠しノンブル。ふだんは出さず、`komagumi export --for` などで印刷用に書き出すときだけ、とじる側の端に小さく入れる
    Hidden,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Margin {
    /// 上の余白（mm）
    pub top: f32,
    /// 下の余白（mm）
    pub bottom: f32,
    /// 左の余白（mm）
    pub left: f32,
    /// 右の余白（mm）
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
    /// 段と段の間
    pub rows: f32,
    /// 同じ段のコマの間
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
    /// 内蔵書体の名前（antique / gothic。英語では comic / comic-italic / bangers）か、作品フォルダからのフォントファイルのパス
    pub font: String,
    /// 文字の大きさ（級。1級 = 0.25mm）
    pub size: f32,
    /// 行送り（文字の大きさに対する倍率）
    #[serde(default = "default_line_height")]
    pub line_height: f32,
    /// 文字の色。`"#384250"` のように書く。`["#ff9a3c", "#ff5277"]` のように2つ書くと、上から下へ色が移る
    #[serde(default)]
    pub color: TextColor,
    /// 文字のまわりのフチの太さ（mm）
    #[serde(default)]
    pub outline: f32,
    /// フチの色
    #[serde(default = "white")]
    pub outline_color: Color,
    /// フチの外側に重ねる、もう1つのフチの太さ（mm）
    #[serde(default)]
    pub outer_outline: f32,
    /// 外側のフチの色
    #[serde(default = "black")]
    pub outer_outline_color: Color,
    /// 文字の影。`{ offset = [0.6, 0.6], color = "#384250", opacity = 0.3 }` のように書く
    pub shadow: Option<Shadow>,
    /// 字間に足す長さ（文字の大きさに対する割合）。負の値で詰める
    #[serde(default)]
    #[schemars(range(min = -0.5, max = 3.0))]
    pub letter_spacing: f32,
    /// フキダシの中の色。`shape = "none"` では使わない。下の7つも同じ
    #[serde(default = "white")]
    pub fill_color: Color,
    /// フキダシの中の色の濃さ（0〜1）。小さいほど、下の絵が透ける
    #[serde(default = "one")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub fill_opacity: f32,
    /// フキダシの線の色。省略すると `[page]` の `balloon_border_color`
    pub border_color: Option<Color>,
    /// フキダシの線の太さ（mm）。0で線なし
    #[serde(default = "balloon_border")]
    pub border_width: f32,
    /// 角の丸みの半径（mm）。`shape = "box"` だけで使う。大きくすると、両端が丸い帯になる
    #[serde(default)]
    pub corner_radius: f32,
    /// 文字と線の間の余白 [横, 縦]（mm）。フキダシの `size` を省略した `shape = "box"` だけで使う。省略すると文字の大きさから決める
    pub padding: Option<[f32; 2]>,
    /// 線の内側に、もう1本の線を引く。値は線と線の間（mm）。1くらいが目安。0で引かない
    #[serde(default)]
    pub double_border: f32,
    /// フキダシの影。書き方は `shadow` と同じ
    pub balloon_shadow: Option<Shadow>,
    /// 漢字だけ書体や大きさを変える
    pub kanji: Option<FacePart>,
    /// かなと約物だけ書体や大きさを変える
    pub kana: Option<FacePart>,
    /// `**言葉**` と書いて強調した所の書体や大きさ。省略すると、日本語では太いゴシック体、英語では斜体
    pub emphasis: Option<FacePart>,
    /// 英字を全部大文字で出す。原稿はふつうに書いておける。英語のマンガのセリフは、大文字だけで書くことが多い
    #[serde(default)]
    pub uppercase: bool,
    /// この形のフキダシに `style` を書かないとき、このスタイルを使う。`["burst"]` など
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

/// 文字の色
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, JsonSchema)]
#[serde(
    untagged,
    expecting = "color は \"#384250\" のように、# と16進数6桁で書いてください。上から下へ色を変えるなら [\"#ff9a3c\", \"#ff5277\"] のように2つ書きます"
)]
pub enum TextColor {
    /// 1色
    Plain(Color),
    /// 上の端と下の端の色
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

/// 一部の文字だけに使う書体
#[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FacePart {
    /// 省略するとスタイルの `font`
    pub font: Option<String>,
    /// 大きさの倍率。字送りは変えない
    #[serde(default = "one")]
    pub scale: f32,
    /// 右へずらす量（文字の大きさに対する割合）。縦書きのときだけ効く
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

/// `pages/NNN.toml`：1ページの原稿
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Page {
    /// 原稿形式の版。今は 1
    #[schemars(extend("const" = SCHEMA))]
    pub schema: u32,
    /// 編集ロック。`true` なら仕上がったページとして、編集を断る。人が編集画面か `komagumi protect` で付けて外す
    #[serde(default)]
    pub locked: bool,
    /// 段と比率によるコマ割り
    #[serde(default)]
    pub layout: Layout,
    /// コマ。`[[panel]]` で1つずつ書く
    #[serde(default, rename = "panel")]
    pub panels: Vec<Panel>,
    /// フキダシと描き文字。`[[balloon]]` で1つずつ、読む順に書く。後のものほど上に描く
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
    /// 段。上から順に書く
    #[serde(default)]
    pub rows: Vec<Row>,
    /// 1段目の上に、余白のほかに空ける高さ（mm）。題名などを置くときに使う
    #[serde(default)]
    pub top: f32,
    /// このページだけの紙の色。省略すると `komagumi.toml` の `background_color`
    pub background_color: Option<Color>,
    /// このページだけの、コマの間の空白（mm）。書かなかったほうは `komagumi.toml` の `gutter`
    #[serde(default)]
    pub gutter: PageGutter,
    /// このページに番号を入れるか。`komagumi.toml` の `page_number` を使うときだけ効く
    #[serde(default = "yes")]
    pub page_number: bool,
    /// このページから始まる話や章の名前。電子書籍の目次に入る
    pub chapter: Option<String>,
    /// 英語版だけの違い
    pub en: Option<LayoutEdition>,
}

/// 英語版の、ページごとの設定。コマ割りは日本語版と同じ
#[derive(Debug, Clone, Default, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LayoutEdition {
    /// 英語版の、話や章の名前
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
    /// 段と段の間
    pub rows: Option<f32>,
    /// 同じ段のコマの間
    pub panels: Option<f32>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Row {
    /// 段の高さの比
    pub height: f32,
    /// コマのID。読む順に書く。IDの代わりに `{ rows = [...] }` と書くと、その場所をさらに段に分ける
    pub panels: Vec<Cell>,
    /// コマの幅の比。省略すると等分
    pub widths: Option<Vec<f32>>,
    /// この段の下の境界の傾き（mm）。正の値で左端が下がり、右端が上がる
    #[serde(default)]
    pub slant: f32,
    /// コマの間の境界の傾き（mm）。正の値で上端が右、下端が左に寄る
    #[serde(default)]
    pub lean: Vec<f32>,
    /// この段と次の段の間の空白（mm）。0でくっつく。省略すると `gutter` の `rows`
    pub gap_below: Option<f32>,
    /// コマの間の空白（mm）。境界ごとに、読む順に書く。0でくっつく。書かなかった境界は `gutter` の `panels`
    #[serde(default)]
    pub gap_between: Vec<f32>,
}

impl Row {
    /// この段にある全部のコマのID。読む順
    pub fn ids(&self) -> Vec<&str> {
        self.panels.iter().flat_map(Cell::ids).collect()
    }
}

/// 段の中の1つの場所
#[derive(Debug, Clone, JsonSchema)]
#[schemars(untagged)]
pub enum Cell {
    /// コマのID
    Panel(String),
    /// この場所だけの段。段をまたぐ縦長のコマの横に、コマを積むときに使う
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
    /// 段。書き方は `layout` の `rows` と同じ。`height` は、この中での比
    pub rows: Vec<Row>,
}

/// 中の書き間違いを、そのままの言葉で伝えるため、自分で読み分ける
impl<'de> Deserialize<'de> for Cell {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct Either;
        impl<'de> Visitor<'de> for Either {
            type Value = Cell;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("コマのID（\"p1\" など）か、縦に積むときの { rows = [...] }")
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
    /// ページ内で重複しない名前
    pub id: String,
    /// 作品フォルダからの画像のパス（PNG、JPEG、WebP）。フォルダの外は使えない
    pub image: Option<PathBuf>,
    /// 画像のうち、コマの中心に置きたい点（0〜1）
    #[serde(default = "center")]
    pub focus: [f32; 2],
    /// 1でコマをちょうど覆う大きさ
    #[serde(default = "one")]
    #[schemars(range(min = 1.0))]
    pub zoom: f32,
    /// 画像を左右反転する。`focus` と `keepout` は、反転する前の画像の位置のまま書く
    #[serde(default)]
    pub flip: bool,
    /// 見せたい範囲。切れたり隠れたりしたときに注意が出る。`label` はしっぽの相手としても使える
    #[serde(default)]
    pub keepout: Vec<Keepout>,
    /// 枠線より手前に描く、背景が透明な人物の絵。枠から飛び出させるときに使う
    pub cutout: Option<Cutout>,
    /// 断ち切りにする辺。ページの外側に面した辺だけ
    #[serde(default)]
    pub bleed: Vec<Edge>,
    /// 枠線を引くか
    #[serde(default = "yes")]
    pub border: bool,
    /// 向かいのページのコマのID。そのコマの絵の続きを、谷間をまたいで描く。見開きで1枚の絵を見せるときに、片方のページにだけ書く。
    /// `image`、`focus`、`zoom`、`flip`、`keepout` は、向かいのコマに書く
    pub continues: Option<String>,
    /// 段組みを使わず、頂点（ページ上のmm）で形を決める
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

/// 枠線より手前、フキダシより奥に描く人物。`at` と `height` を省略し、コマの `image` と縦横比が同じなら、`image` にぴったり重なる
#[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Cutout {
    /// 作品フォルダからの画像のパス。人物だけを切り抜いた、背景が透明なPNGかWebP
    pub image: PathBuf,
    /// 飛び出してよい辺。ほかの辺では枠線の内側で切れる。飛び出す所が横にも広いときは、左右も書く
    #[serde(default)]
    pub edges: Vec<Edge>,
    /// 人物の中心の位置。フキダシの `at` と同じく、コマに対する割合。透明な余白は数えない
    pub at: Option<[f32; 2]>,
    /// 人物の高さ。コマの高さに対する割合で、1なら同じ高さ。透明な余白は数えない
    #[schemars(range(min = 0.01, max = 20.0))]
    pub height: Option<f32>,
    /// 何人かが離れて写っているとき、1人だけを使う。その人の体のどこかの点を、画像に対する割合 [横, 縦] で書く
    pub pick: Option<[f32; 2]>,
    /// 左右反転する。`pick` と `keepout` は、反転する前の画像の位置のまま書く
    #[serde(default)]
    pub flip: bool,
    /// この絵の中の、見せたい範囲。書き方と働きは、コマの `keepout` と同じ
    #[serde(default)]
    pub keepout: Vec<Keepout>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Keepout {
    /// 「顔」「手」などの名前
    pub label: String,
    /// 画像に対する割合 [左, 上, 幅, 高さ]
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
    /// ページ内で重複しない名前
    pub id: String,
    /// 位置の基準にするコマのID。`header` と書くと1段目のコマより上（題名など）、`page` と書くとページ全体
    pub panel: String,
    /// フキダシの形
    #[serde(default)]
    pub shape: Shape,
    /// `komagumi.toml` の書体スタイルの名前。省略すると、`shapes` にこの形を書いたスタイルか、`normal`
    #[serde(default)]
    pub style: String,
    /// `style` を省略したので、形に合わせて選んだ
    #[serde(skip)]
    pub style_by_shape: bool,
    /// 中心の位置。`panel` に対する割合（左上が0,0、右下が1,1）
    pub at: [f32; 2],
    /// 大きさ [幅, 高さ]（mm）。省略すると文字量から決める
    pub size: Option<[f32; 2]>,
    /// しっぽの先。同じコマの `keepout` の `label` か、`at` と同じ基準の位置 [横, 縦]。省略するとしっぽなし
    pub tail_to: Option<TailTo>,
    /// しっぽの先と `keepout` の間（mm）。`tail_to` に `label` を書いたときだけ効く。省略すると、相手の大きさから決める。
    /// フキダシが近くて描けないときは、自動で詰める
    #[schemars(range(min = 0.0, max = 30.0))]
    pub tail_gap: Option<f32>,
    /// つなぐ相手のフキダシのID。同じ人が続けて話すときに、2つを1つの形にする。塗りと線は、先に書いたほうのスタイルになる
    pub connect_to: Option<String>,
    /// コマの枠の中だけに描く。枠からはみ出す所は、枠線の内側で切れる。つないだものは、先に書いたほうに合わせる
    #[serde(default)]
    pub clip: bool,
    /// 文字の倍率
    #[serde(default = "one")]
    pub font_scale: f32,
    /// 1行の字数の上限。0で自動の改行をやめる。省略すると、改行のない長い文だけを折る
    pub wrap: Option<u32>,
    /// 横書きにする。行は中央にそろえる。省略すると、日本語の作品は縦書き、英語の作品は横書き
    #[serde(rename = "horizontal")]
    pub written_horizontal: Option<bool>,
    /// 省略したときの値も決めた、横書きか
    #[serde(skip)]
    pub horizontal: bool,
    /// 文字を回す角度（度）。正の値で時計回り。`shape = "none"` のときだけ使える
    #[serde(default)]
    #[schemars(range(min = -180.0, max = 180.0))]
    pub angle: f32,
    /// セリフ。改行した所で行が変わる。ルビは `｜漢字《かんじ》`、強調は `**言葉**`
    pub text: String,
    /// この言葉の版だけに出す。省略すると、日本語版と英語版の両方に出す
    pub only: Option<Language>,
    /// 英語版のセリフと、日本語版と違う所
    pub en: Option<BalloonEdition>,
    /// 英語版で開いているときの、もとのセリフ。英語版だけのフキダシにはない
    #[serde(skip)]
    pub original: Option<String>,
    /// 英語版で開いているのに、英語のセリフがまだない。もとの言葉のまま組む
    #[serde(skip)]
    pub untranslated: bool,
}

/// 英語版のフキダシ。省略した項目は、日本語版と同じ
#[derive(Debug, Clone, Default, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BalloonEdition {
    /// 英語のセリフ
    pub text: Option<String>,
    /// 中心の位置。基準にするコマは日本語版と同じ
    pub at: Option<[f32; 2]>,
    /// 大きさ [幅, 高さ]（mm）。省略すると、日本語版に `size` があっても、英語のセリフの量から決める
    pub size: Option<[f32; 2]>,
    /// 位置の基準にするコマのID
    pub panel: Option<String>,
    /// フキダシの形
    pub shape: Option<Shape>,
    /// 書体スタイルの名前
    pub style: Option<String>,
    /// しっぽの先。`""` と書くと、日本語版にしっぽがあっても付けない
    pub tail_to: Option<TailTo>,
    /// しっぽの先と `keepout` の間（mm）
    #[schemars(range(min = 0.0, max = 30.0))]
    pub tail_gap: Option<f32>,
    /// つなぐ相手のフキダシのID。`""` と書くと、日本語版でつないでいてもつながない
    pub connect_to: Option<String>,
    /// コマの枠の中だけに描く
    pub clip: Option<bool>,
    /// 文字の倍率
    pub font_scale: Option<f32>,
    /// 1行の文字数の上限。0で自動の改行をやめる。省略すると、フキダシの形に合わせて折る
    pub wrap: Option<u32>,
    /// 横書きにする。省略すると横書き
    pub horizontal: Option<bool>,
    /// 文字を回す角度（度）。`shape = "none"` のときだけ使える
    #[schemars(range(min = -180.0, max = 180.0))]
    pub angle: Option<f32>,
}

/// しっぽの先の書き方
#[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
#[serde(untagged, expecting = "tail_to は [横, 縦] か、同じコマの keepout の label で書いてください")]
pub enum TailTo {
    /// コマに対する割合
    At([f32; 2]),
    /// 同じコマの `keepout` の `label`（`continues` のコマなら、向かいのコマのもの）。その手前まで伸ばす
    Keepout(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    /// 楕円
    #[default]
    Ellipse,
    /// ナレーション用の四角
    Box,
    /// 叫びのトゲ
    Burst,
    /// 考えごとの雲
    Cloud,
    /// ゆれた線。脱力や震え声
    Wavy,
    /// 放射状の線で囲む、ウニフラッシュ。強い驚き
    Flash,
    /// 文字だけ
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
        let known = if known.is_empty() { "なし".into() } else { known.join(", ") };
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
            return Err(Error::Edit("ページ番号は1以上にしてください".into()));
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
            std::io::ErrorKind::InvalidData => {
                invalid(&path, "文字コードがUTF-8ではありません。UTF-8で保存し直してください")
            }
            _ => Error::Io { path, cause },
        }
    })
}

fn invalid(path: &str, message: impl Into<String>) -> Error {
    Error::Invalid { path: path.into(), message: message.into() }
}

fn parse<T: serde::de::DeserializeOwned>(source: &str, path: &str) -> Result<T> {
    toml::from_str(source).map_err(|e| Error::Syntax { path: path.into(), message: e.to_string() })
}

fn check_schema(schema: u32, path: &str) -> Result<()> {
    if schema == SCHEMA {
        return Ok(());
    }
    Err(invalid(path, format!("schema = {schema} には対応していません（この版が読めるのは {SCHEMA}）")))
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
            format!(
                "cover の画像 {cover} は作品フォルダの外にあります。中にコピーして、そこからの相対パスを書いてください"
            ),
        ));
    }
    let p = &book.page;
    let area = [p.size[0] - p.margin.left - p.margin.right, p.size[1] - p.margin.top - p.margin.bottom];
    let lengths = [p.bleed, p.border, p.gutter.rows, p.gutter.panels];
    if !area.iter().all(|v| v.is_finite() && *v > 0.0) || !lengths.iter().all(|v| v.is_finite() && *v >= 0.0) {
        return Err(invalid(path, "page の寸法が正しくありません（余白を引いた残りが正、他は0以上）"));
    }
    if p.size.iter().any(|v| *v > 1200.0) {
        return Err(invalid(path, "page.size が大きすぎます（単位はmm、上限1200）"));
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
            format!("page.page_number: スタイル「{style}」がありません（{}）", known_styles(&book)),
        ));
    }
    if let Some(en) = &book.en {
        if book.language == Language::En {
            return Err(invalid(path, "作品の言葉が英語なので、英語版の [en] は要りません。[en] を消してください"));
        }
        if let Some(name) = en.styles.keys().find(|name| !book.styles.contains_key(*name)) {
            return Err(invalid(
                path,
                format!("en.styles.{name}: スタイル「{name}」がありません（{}）", known_styles(&book)),
            ));
        }
        check_styles(&book.edition(Language::En)?, &format!("{path} の [en]"))?;
    }
    Ok(book)
}

fn check_styles(book: &Book, path: &str) -> Result<()> {
    for (name, s) in &book.styles {
        if !(s.size.is_finite() && s.size > 0.0 && s.line_height.is_finite() && s.line_height > 0.0) {
            return Err(invalid(path, format!("styles.{name}: size と line_height は正の数にしてください")));
        }
        if !(s.outline.is_finite() && s.outline >= 0.0) {
            return Err(invalid(path, format!("styles.{name}: outline は0以上の数（mm）にしてください")));
        }
        let [across, down] = s.padding.unwrap_or_default();
        let widths = [s.outer_outline, s.border_width, s.corner_radius, s.double_border, across, down];
        if !widths.iter().all(|v| v.is_finite() && *v >= 0.0) {
            return Err(invalid(
                path,
                format!(
                    "styles.{name}: outer_outline、border_width、corner_radius、double_border、padding は0以上の数（mm）にしてください"
                ),
            ));
        }
        let shadows = [s.shadow, s.balloon_shadow];
        let shades = [Some(s.fill_opacity), s.shadow.map(|s| s.opacity), s.balloon_shadow.map(|s| s.opacity)];
        if !shades.iter().flatten().all(|v| (0.0..=1.0).contains(v)) {
            return Err(invalid(path, format!("styles.{name}: fill_opacity と影の opacity は0〜1の数にしてください")));
        }
        if shadows.iter().flatten().any(|s| !s.offset.iter().all(|v| v.is_finite())) {
            return Err(invalid(path, format!("styles.{name}: 影の offset は数（mm）を2つ書いてください")));
        }
        if !(-0.5..=3.0).contains(&s.letter_spacing) {
            return Err(invalid(path, format!("styles.{name}: letter_spacing は-0.5〜3の数にしてください")));
        }
        for (part, face) in [("kanji", &s.kanji), ("kana", &s.kana), ("emphasis", &s.emphasis)] {
            if face.as_ref().is_some_and(|f| !(f.scale.is_finite() && f.scale > 0.0 && f.shift.is_finite())) {
                return Err(invalid(path, format!("styles.{name}.{part}: scale は正の数、shift は数にしてください")));
            }
        }
    }
    let mut taken: Vec<(Shape, &str)> = vec![];
    for (name, shape) in book.styles.iter().flat_map(|(name, s)| s.shapes.iter().map(move |shape| (name, *shape))) {
        if let Some((_, other)) = taken.iter().find(|t| t.0 == shape) {
            let shape = shape.name();
            return Err(invalid(
                path,
                format!(
                    "styles.{other} と styles.{name} の shapes に、同じ形「{shape}」があります。1つの形に使えるスタイルは1つなので、片方から消してください"
                ),
            ));
        }
        taken.push((shape, name));
    }
    Ok(())
}

fn known_styles(book: &Book) -> String {
    format!("使えるもの: {}", book.styles.keys().map(String::as_str).collect::<Vec<_>>().join(", "))
}

/// ページの原稿に書かれた、別の所に書く項目の案内
fn misplaced(message: &str) -> Option<String> {
    if message.contains("unknown variant `double`") {
        return Some(format!(
            "二重の線は形ではなく、{BOOK_FILE} の [styles.名前] に double_border = 1.0 と書きます。どの形でも使えます"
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
        return Some(format!(
            "{key} は、{BOOK_FILE} の [styles.名前] に書く項目です。フキダシには style = \"名前\" と書いてください"
        ));
    }
    match key {
        "gap_below" | "gap_between" => return Some(format!("{key} は、layout.rows の段の中に書いてください")),
        "gutter" => {
            return Some(format!(
                "gutter は、[layout] か {BOOK_FILE} の [page] に書いてください。1か所だけ変えるなら、段に gap_below か gap_between と書きます"
            ));
        }
        _ => {}
    }
    ["background_color", "page_number", "chapter"].contains(&key).then(|| format!("{key} は [layout] に書いてください"))
}

/// `b` を `to` につなげない理由
fn unjoinable(balloons: &[Balloon], b: &Balloon, to: &str) -> Option<String> {
    let find = |id: &str| balloons.iter().find(|o| o.id == id);
    let Some(other) = find(to) else {
        return Some(format!("connect_to の指すフキダシ「{to}」がありません。connect_to を消すか、書き直してください"));
    };
    if let Some(wrong) = [b, other].into_iter().find(|o| !o.shape.joins()) {
        return Some(format!(
            "「{}」は shape = \"{}\" なので、connect_to でつなげません。shape を変えるか、connect_to を消してください",
            wrong.id,
            wrong.shape.name()
        ));
    }
    // 相手をたどって、自分に戻ってこないか
    let mut next = Some(other);
    for _ in 0..balloons.len() {
        match next {
            Some(o) if o.id == b.id => {
                return Some(format!(
                    "connect_to が「{to}」との間で輪になっています。続けて話すほうにだけ書いてください"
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
        let at = format!("{within}{}段目", i + 1);
        let count = row.panels.len();
        if !positive(&row.height) || count == 0 {
            return Err(format!("{at}: height は正の数、panels は1つ以上にしてください"));
        }
        if row.widths.as_ref().is_some_and(|w| w.len() != count || !w.iter().all(positive)) {
            return Err(format!("{at}: widths はコマと同じ数（{count}個）の正の数にしてください"));
        }
        for (key, list) in [("lean", &row.lean), ("gap_between", &row.gap_between)] {
            if list.len() >= count {
                return Err(format!("{at}: {key} はコマの境界の数（{}個）までです", count - 1));
            }
        }
        if !row.gap_below.iter().chain(&row.gap_between).all(|v| v.is_finite() && *v >= 0.0) {
            return Err(format!("{at}: gap_below と gap_between は0以上の数（mm）にしてください"));
        }
        for (k, cell) in row.panels.iter().enumerate() {
            match cell {
                Cell::Panel(id) if !page.panels.iter().any(|p| p.id == *id) => {
                    return Err(format!("{at}: コマ「{id}」の [[panel]] がありません"));
                }
                Cell::Panel(id) if !placed.insert(id) => return Err(format!("{at}: コマ「{id}」が2回出てきます")),
                Cell::Panel(_) => {}
                Cell::Rows(stack) if stack.rows.is_empty() => {
                    return Err(format!("{at}の{}番目: 中の rows に、段を1つ以上書いてください", k + 1));
                }
                Cell::Rows(stack) => check_rows(page, &stack.rows, &format!("{at}の{}番目の中の", k + 1), placed)?,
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
            return Err(invalid(path, format!("ID「{id}」が重複しています")));
        }
    }

    let positive = |v: &f32| v.is_finite() && *v > 0.0;
    let setup = &book.page;
    let usable = setup.size[1] - setup.margin.top - setup.margin.bottom;
    if !(0.0..usable).contains(&page.layout.top) {
        return Err(invalid(path, format!("layout.top は、0以上で{usable}mmより小さい数にしてください")));
    }
    let gutter = page.layout.gutter(setup);
    if ![gutter.rows, gutter.panels].iter().all(|v| v.is_finite() && *v >= 0.0) {
        return Err(invalid(path, "layout.gutter の rows と panels は、0以上の数（mm）にしてください"));
    }
    let mut placed = HashSet::new();
    check_rows(&page, &page.layout.rows, "layout.rows の", &mut placed).map_err(|e| invalid(path, e))?;
    for p in &page.panels {
        match &p.polygon {
            Some(_) if placed.contains(p.id.as_str()) => {
                return Err(invalid(path, format!("コマ「{}」: polygon を使うコマは layout から外してください", p.id)));
            }
            Some(points) if points.len() < 3 => {
                return Err(invalid(path, format!("コマ「{}」: polygon には3つ以上の頂点が必要です", p.id)));
            }
            None if !placed.contains(p.id.as_str()) => {
                return Err(invalid(path, format!("コマ「{}」が layout.rows にありません", p.id)));
            }
            _ => {}
        }
        if !(p.zoom.is_finite() && p.zoom >= 1.0) {
            return Err(invalid(
                path,
                format!("コマ「{}」: zoom は1以上にしてください（1でコマをちょうど覆う）", p.id),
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
                format!(
                    "コマ「{}」: continues のコマには {key} を書けません。向かいのページのコマに書いてください",
                    p.id
                ),
            ));
        }
        if p.image.as_ref().is_some_and(|i| i.as_os_str().is_empty()) {
            return Err(invalid(path, format!("コマ「{}」: image が空です", p.id)));
        }
        if let Some(c) = &p.cutout {
            let wrong = |what: &str| Err(invalid(path, format!("コマ「{}」の cutout: {what}", p.id)));
            if c.image.as_os_str().is_empty() {
                return wrong("image が空です");
            }
            if c.at.is_some_and(|at| !at.iter().all(|v| v.is_finite())) {
                return wrong("at は数を2つ書いてください");
            }
            if c.height.is_some_and(|h| !(0.01..=20.0).contains(&h)) {
                return wrong("height は0.01〜20の数にしてください（1でコマと同じ高さ）");
            }
            if c.pick.is_some_and(|at| !at.iter().all(|v| (0.0..=1.0).contains(v))) {
                return wrong("pick は0〜1の数を2つ書いてください");
            }
        }
    }
    for b in &page.balloons {
        let panel = page.panels.iter().find(|p| p.id == b.panel);
        if panel.is_none() && b.panel == HEADER && setup.margin.top + page.layout.top <= 0.0 {
            return Err(invalid(
                path,
                format!(
                    "フキダシ「{}」: コマの上に空きがありません。[layout] に top = 13 のように書いて空けてください",
                    b.id
                ),
            ));
        }
        if panel.is_none() && ![WHOLE_PAGE, HEADER].contains(&b.panel.as_str()) {
            return Err(invalid(
                path,
                format!(
                    "フキダシ「{}」: コマ「{}」がありません。コマの上を基準にするなら \"{HEADER}\"、ページ全体なら \"{WHOLE_PAGE}\" と書いてください",
                    b.id, b.panel
                ),
            ));
        }
        if b.clip && panel.is_none() {
            return Err(invalid(
                path,
                format!(
                    "フキダシ「{}」: clip は、コマの中のフキダシだけで使えます。clip を消すか、panel にコマのIDを書いてください",
                    b.id
                ),
            ));
        }
        if !(-180.0..=180.0).contains(&b.angle) {
            return Err(invalid(path, format!("フキダシ「{}」: angle は-180〜180の数（度）にしてください", b.id)));
        }
        if b.angle != 0.0 && b.shape != Shape::None {
            return Err(invalid(
                path,
                format!("フキダシ「{}」: angle は shape = \"none\"（文字だけ）のときだけ使えます", b.id),
            ));
        }
        if let Some(problem) = b.connect_to.as_ref().and_then(|to| unjoinable(&page.balloons, b, to)) {
            return Err(invalid(path, format!("フキダシ「{}」: {problem}", b.id)));
        }
        // 向かいのページの絵にある名前は、ここでは分からない
        if let Some(TailTo::Keepout(label)) = &b.tail_to
            && panel.is_none_or(|p| p.continues.is_none())
        {
            let known: Vec<_> = panel.iter().flat_map(|p| p.keepouts()).map(|k| k.label.as_str()).collect();
            let problem = match known.iter().filter(|k| *k == label).count() {
                1 => None,
                0 if known.is_empty() => Some("ありません（ここには keepout がありません）".into()),
                0 => Some(format!("ありません（使えるもの: {}）", known.join(", "))),
                _ => Some("2つ以上あります。label を別の名前にしてください".into()),
            };
            if let Some(problem) = problem {
                return Err(invalid(
                    path,
                    format!("フキダシ「{}」: tail_to の指す keepout「{label}」が「{}」に{problem}", b.id, b.panel),
                ));
            }
        }
        if !book.styles.contains_key(&b.style) {
            return Err(invalid(
                path,
                format!("フキダシ「{}」: スタイル「{}」がありません（{}）", b.id, b.style, known_styles(book)),
            ));
        }
        if b.tail_gap.is_some_and(|gap| !(0.0..=30.0).contains(&gap)) {
            return Err(invalid(path, format!("フキダシ「{}」: tail_gap は0〜30の数（mm）にしてください", b.id)));
        }
        if !positive(&b.font_scale) || b.size.is_some_and(|s| !s.iter().all(positive)) {
            return Err(invalid(path, format!("フキダシ「{}」: size と font_scale は正の数にしてください", b.id)));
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
            ("{ rows = [] }", "段を1つ以上"),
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
        assert!(e.contains("b1") && e.contains("「手」") && e.contains("使えるもの: 顔"), "{e}");
        assert!(error(&page("", "\"顔\"")).contains("ここには keepout がありません"));
        assert!(error(&page(&format!("keepout = [{face}, {face}]"), "\"顔\"")).contains("2つ以上"));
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
        assert!(e.contains("styles.名前") && e.contains("style = "), "{e}");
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
        assert!(error(&page(["", "b7", ""], "box")).contains("「b7」がありません"));
        for links in [["b0", "", ""], ["b1", "b0", ""], ["b1", "b2", "b0"]] {
            assert!(error(&page(links, "box")).contains("輪になって"), "{links:?}");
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
        assert!(read("{ style = \"none\" }").unwrap_err().to_string().contains("使えるもの"));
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
        assert!(error(&title("clip = true\n")).contains("clip を消すか"));
        assert!(error(&ONE.replace("[layout]", "[layout]\ntop = 229")).contains("layout.top"));
        assert!(error(&ONE.replace("[layout]", "[layout]\ntop = -1")).contains("layout.top"));
    }

    #[test]
    fn newer_schema_is_refused() {
        assert!(error("schema = 2").contains("対応していません"));
    }
}
