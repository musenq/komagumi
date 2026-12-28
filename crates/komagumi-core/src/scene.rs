//! 描画に依存しない、配置済みの図形と文字。PNGもPDFも編集画面もこれだけを読む。

use std::path::PathBuf;

use crate::diagnostic::Diagnostic;
use crate::fit::Fit;
use crate::font::Fonts;
use crate::layout::{Point, Polygon};

pub struct Scene {
    /// 仕上がり寸法（mm）
    pub size: [f32; 2],
    pub bleed: f32,
    /// 下から順に描く
    pub items: Vec<Item>,
    pub fonts: Fonts,
    pub diagnostics: Vec<Diagnostic>,
}

pub enum Item {
    Image {
        panel: String,
        path: PathBuf,
        clip: Polygon,
        fit: Fit,
    },
    /// 同じ色の図形をまとめて描く。線を全部引いてから塗るので、重なった図形は1つにつながる
    Shapes {
        paths: Vec<Vec<Segment>>,
        stroke: Option<f32>,
        fill: Option<Gray>,
    },
    Glyphs {
        glyphs: Vec<Glyph>,
        /// 字形の元の文字。PDFから文字を取り出せるようにする
        text: String,
        /// 白フチの太さ（mm）。全部の字形のフチを引いてから、文字を塗る
        outline: f32,
    },
}

/// 0が黒、255が白
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gray(pub u8);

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
