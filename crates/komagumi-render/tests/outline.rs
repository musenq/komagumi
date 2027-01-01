//! 黒い絵の上の文字が、白フチで読めるようになるか。

use komagumi_core::Scene;
use komagumi_core::font::Fonts;
use komagumi_core::manuscript::Language;
use komagumi_core::scene::{Color, Glyph, Item, Part, Segment};
use komagumi_core::text::{Face, Setting, Wrap, typeset};
use komagumi_render::{Area, Options, render};

fn white_pixels(outline: f32) -> usize {
    let mut fonts = Fonts::default();
    let font = fonts.load("gothic", std::path::Path::new(".")).unwrap();
    let face = Face::plain(font);
    let setting = Setting {
        fonts: &fonts.list,
        base: face,
        kanji: face,
        kana: face,
        strong: face,
        size: 10.0,
        line_height: 1.4,
        wrap: Wrap::Never,
        horizontal: false,
        spacing: 0.0,
        language: Language::Ja,
        uppercase: false,
    };
    let block = typeset(&setting, "ダン");
    let glyphs =
        block.glyphs.iter().map(|g| Glyph { origin: [g.origin[0] + 20.0, g.origin[1] + 20.0], ..*g }).collect();
    let black = vec![
        Segment::Move([-1.0, -1.0]),
        Segment::Line([41.0, -1.0]),
        Segment::Line([41.0, 41.0]),
        Segment::Line([-1.0, 41.0]),
        Segment::Close,
    ];
    let items = vec![
        Item::plain(Part::Guide, vec![black], Color::BLACK),
        Item::Glyphs {
            part: Part::Guide,
            glyphs,
            text: block.text,
            color: Color::BLACK,
            gradient: None,
            outlines: Some((outline, Color::WHITE)).filter(|o| o.0 > 0.0).into_iter().collect(),
            shadow: None,
            clip: None,
        },
    ];
    let scene = Scene {
        size: [40.0, 40.0],
        bleed: 0.0,
        edges: [0.0; 4],
        background: Color::WHITE,
        items,
        fonts,
        diagnostics: vec![],
        for_print: vec![],
    };
    let page = render(&scene, Options { dpi: 72.0, area: Area::Trim }).unwrap();
    page.rgb.iter().step_by(3).filter(|v| **v > 200).count()
}

#[test]
fn outline_makes_text_visible_on_black() {
    assert_eq!(white_pixels(0.0), 0);
    let (thin, thick) = (white_pixels(0.5), white_pixels(1.0));
    assert!(thin > 100 && thick > thin, "{thin} {thick}");
}
