//! 字形の輪郭を、ページ上の図形として取り出す。

use komagumi_core::font::Font;
use komagumi_core::layout::Point;
use komagumi_core::scene::{Glyph, Segment};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider};

/// 空白のように輪郭のない字形は除く
pub fn paths(fonts: &[Font], glyphs: &[Glyph]) -> Vec<Vec<Segment>> {
    glyphs
        .chunk_by(|a, b| a.font == b.font)
        .flat_map(|run| {
            // 読み込み時に確かめてあるので、ここで失敗することはない
            let outlines = run
                .first()
                .and_then(|g| FontRef::from_index(&fonts[g.font].data, 0).ok())
                .map(|face| face.outline_glyphs());
            run.iter().filter_map(move |g| {
                let outline = outlines.as_ref()?.get(GlyphId::new(g.id))?;
                let mut pen = Pen { path: Vec::new(), glyph: g };
                outline.draw(DrawSettings::unhinted(Size::new(1.0), LocationRef::default()), &mut pen).ok()?;
                (!pen.path.is_empty()).then_some(pen.path)
            })
        })
        .collect()
}

/// フォントの輪郭を、ページ上の位置に変えながら受け取る
struct Pen<'a> {
    path: Vec<Segment>,
    glyph: &'a Glyph,
}

impl Pen<'_> {
    fn at(&self, x: f32, y: f32) -> Point {
        let ([ox, oy], [xx, yx, xy, yy]) = (self.glyph.origin, self.glyph.matrix);
        [ox + xx * x + xy * y, oy + yx * x + yy * y]
    }
}

impl OutlinePen for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.push(Segment::Move(self.at(x, y)));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.path.push(Segment::Line(self.at(x, y)));
    }
    fn quad_to(&mut self, ax: f32, ay: f32, x: f32, y: f32) {
        self.path.push(Segment::Quad(self.at(ax, ay), self.at(x, y)));
    }
    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        self.path.push(Segment::Cubic(self.at(ax, ay), self.at(bx, by), self.at(x, y)));
    }
    fn close(&mut self) {
        self.path.push(Segment::Close);
    }
}
