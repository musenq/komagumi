//! 描画に依存しない、配置済みの図形と文字。PNGもPDFも編集画面もこれだけを読む。

use std::path::PathBuf;

use crate::font::Fonts;
use crate::layout::{Point, Polygon};
use crate::manuscript::Keepout;

pub struct Scene {
    /// 仕上がり寸法（mm）
    pub size: [f32; 2],
    pub bleed: f32,
    /// 下から順に描く
    pub items: Vec<Item>,
    pub fonts: Fonts,
    pub warnings: Vec<String>,
}

pub enum Item {
    Image {
        panel: String,
        path: PathBuf,
        clip: Polygon,
        focus: Point,
        zoom: f32,
        keepout: Vec<Keepout>,
    },
    /// 同じ色の図形をまとめて描く。線を全部引いてから塗るので、重なった図形は1つにつながる
    Shapes {
        paths: Vec<Vec<Segment>>,
        stroke: Option<f32>,
        fill: Option<Gray>,
    },
    Glyphs {
        font: usize,
        glyphs: Vec<Glyph>,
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
    pub id: u32,
    pub origin: Point,
    pub matrix: [f32; 4],
}
