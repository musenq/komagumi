//! 描画に依存しない、配置済みの図形と文字。PNGもPDFも編集画面もこれだけを読む。

use std::borrow::Cow;
use std::path::PathBuf;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::Deserialize;

use crate::diagnostic::Diagnostic;
use crate::fit::Fit;
use crate::font::Fonts;
use crate::layout::{Point, Polygon};

pub struct Scene {
    /// 仕上がり寸法（mm）
    pub size: [f32; 2],
    pub bleed: f32,
    /// 印刷用に書き出すとき、仕上がりから外へ広げる幅（mm） [左, 上, 右, 下]。ふつうは、どれも `bleed`
    pub edges: [f32; 4],
    /// 紙の色。塗り足しまで塗る
    pub background: Color,
    /// 下から順に描く
    pub items: Vec<Item>,
    pub fonts: Fonts,
    pub diagnostics: Vec<Diagnostic>,
    /// 印刷するときだけ知らせる注意
    pub for_print: Vec<Diagnostic>,
}

pub enum Item {
    Image {
        panel: String,
        path: PathBuf,
        clip: Polygon,
        fit: Fit,
        /// 枠線より手前に描く、切り抜いた絵か
        cutout: bool,
        /// この点につながった所だけを描く（絵に対する割合）
        pick: Option<Point>,
    },
    /// 同じ色の図形をまとめて描く。線を全部引いてから塗るので、重なった図形は1つにつながる
    Shapes {
        part: Part,
        paths: Vec<Vec<Segment>>,
        /// 線の太さ（mm）と色
        stroke: Option<(f32, Color)>,
        fill: Option<Color>,
        /// 塗りの濃さ（0〜1）。線は透けない
        opacity: f32,
        /// 線まで含めた形の影。透ける塗りの下には敷かない
        shadow: Option<Shadow>,
        /// この形の中だけに描く
        clip: Option<Polygon>,
    },
    Glyphs {
        part: Part,
        glyphs: Vec<Glyph>,
        /// 字形の元の文字。PDFから文字を取り出せるようにする
        text: String,
        color: Color,
        /// 色を移すときの、終わりの色
        gradient: Option<Gradient>,
        /// 文字の縁からの太さ（mm）と色。外側のフチから順に、全部の字形のフチを引いてから、文字を塗る
        outlines: Vec<(f32, Color)>,
        shadow: Option<Shadow>,
        /// この形の中だけに描く
        clip: Option<Polygon>,
    },
}

impl Item {
    /// 1色で塗るだけの図形
    pub fn plain(part: Part, paths: Vec<Vec<Segment>>, fill: Color) -> Self {
        Self::Shapes { part, paths, stroke: None, fill: Some(fill), opacity: 1.0, shadow: None, clip: None }
    }

    /// 図形や文字を、`within` の中だけに描く
    pub fn cut_to(&mut self, within: &Polygon) {
        match self {
            Self::Image { .. } => {}
            Self::Shapes { clip, .. } | Self::Glyphs { clip, .. } => *clip = Some(within.clone()),
        }
    }
}

/// 図形や文字が、何の一部か。レイヤーを分けて書き出すときに使う
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    /// コマの枠線
    Border,
    /// フキダシのID。つないだものは `b1+b2`
    Balloon(String),
    /// ページ番号
    Number,
    /// トンボ
    Marks,
    /// 確認用の表示
    Guide,
}

/// `color` から `to` へ、`line` に沿って移る色
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gradient {
    pub to: Color,
    /// 始まりと終わりの位置（mm）
    pub line: [Point; 2],
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
#[schemars(description = tr!("文字やフキダシの下に、ずらして敷く影", "Shadow placed under text or a balloon, with an offset"))]
pub struct Shadow {
    #[schemars(description = tr!("ずらす量 [右, 下]（mm）", "Offset [right, down] (mm)"))]
    pub offset: [f32; 2],
    #[schemars(description = tr!("影の色", "Color of the shadow"))]
    pub color: Color,
    #[schemars(description = tr!("影の濃さ（0〜1）", "Opacity of the shadow (0 to 1)"))]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: f32,
}

impl Default for Shadow {
    fn default() -> Self {
        Self { offset: [0.6, 0.6], color: Color::BLACK, opacity: 0.3 }
    }
}

/// 赤、緑、青。原稿には `"#384250"` か `"#345"` の形で書く
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Color(pub [u8; 3]);

impl Color {
    pub const BLACK: Self = Self::gray(0);
    pub const WHITE: Self = Self::gray(255);

    /// 0が黒、255が白
    pub const fn gray(v: u8) -> Self {
        Self([v; 3])
    }

    /// この色の上で読める、黒か白
    pub fn contrast(self) -> Self {
        let [r, g, b] = self.0.map(f32::from);
        if r * 0.3 + g * 0.59 + b * 0.11 < 128.0 { Self::WHITE } else { Self::BLACK }
    }
}

impl TryFrom<String> for Color {
    type Error = String;

    fn try_from(s: String) -> std::result::Result<Self, String> {
        let digits: Option<Vec<u8>> =
            s.strip_prefix('#').and_then(|h| h.chars().map(|c| Some(c.to_digit(16)? as u8)).collect());
        match digits.as_deref() {
            Some(&[r, g, b]) => Ok(Self([r, g, b].map(|v| v * 17))),
            Some(&[a, b, c, d, e, f]) => Ok(Self([[a, b], [c, d], [e, f]].map(|[h, l]| h * 16 + l))),
            _ => Err(trf!(
                "色「{s}」を読めません。\"#384250\" のように、# と16進数6桁で書いてください",
                "Cannot read the color \"{s}\". Write # and 6 hex digits, such as \"#384250\""
            )),
        }
    }
}

impl JsonSchema for Color {
    fn schema_name() -> Cow<'static, str> {
        "Color".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "pattern": "^#([0-9A-Fa-f]{3}|[0-9A-Fa-f]{6})$" })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Segment {
    Move(Point),
    Line(Point),
    Quad(Point, Point),
    Cubic(Point, Point, Point),
    Close,
}

/// 1つの字形。`matrix`は、フォント座標（em単位、yは上向き）からmmへの変換 [xx, yx, xy, yy]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glyph {
    /// フォントの番号（`Fonts::list`）
    pub font: usize,
    pub id: u32,
    pub origin: Point,
    pub matrix: [f32; 4],
    /// 元の文字の範囲（バイト）[始まり, 終わり]
    pub text: [usize; 2],
}

/// 曲線を折れ線に直す。重なりを調べるのに使う
pub fn flatten(path: &[Segment]) -> Polygon {
    const STEPS: usize = 8;
    let mut out: Vec<Point> = Vec::new();
    let mut from = [0.0, 0.0];
    for s in path {
        let mut curve = |f: &dyn Fn(f32) -> Point| out.extend((1..=STEPS).map(|i| f(i as f32 / STEPS as f32)));
        match *s {
            Segment::Move(p) | Segment::Line(p) => {
                out.push(p);
                from = p;
            }
            Segment::Quad(a, p) => {
                curve(&|t| {
                    let u = 1.0 - t;
                    [0, 1].map(|i| u * u * from[i] + 2.0 * u * t * a[i] + t * t * p[i])
                });
                from = p;
            }
            Segment::Cubic(a, b, p) => {
                curve(&|t| {
                    let u = 1.0 - t;
                    [0, 1].map(|i| {
                        u * u * u * from[i] + 3.0 * u * u * t * a[i] + 3.0 * u * t * t * b[i] + t * t * t * p[i]
                    })
                });
                from = p;
            }
            Segment::Close => {}
        }
    }
    Polygon(out)
}
