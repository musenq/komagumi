//! 原稿1ページからシーンを作る。

use crate::font::Fonts;
use crate::scene::{Gray, Item, Scene, Segment};
use crate::{Page, Project, Result, balloon, layout, text};

/// 1級の長さ（mm）
const Q: f32 = 0.25;
/// フキダシの線の太さ（mm）
const OUTLINE: f32 = 0.5;
/// 裁断のずれを見込み、文字を置かない幅（mm）
const SAFE: f32 = 3.0;

const WHITE: Gray = Gray(255);

pub fn compose(project: &Project, page: &Page) -> Result<Scene> {
    let setup = &project.book.page;
    let mut warnings = Vec::new();
    let mut fonts = Fonts::default();
    let mut items = Vec::new();
    let panels = layout::panels(page, setup, &mut warnings);

    for p in &page.panels {
        if let Some(image) = &p.image {
            items.push(Item::Image {
                panel: p.id.clone(),
                path: project.root.join(image),
                clip: panels[&p.id].clip.clone(),
                focus: p.focus,
                zoom: p.zoom,
                keepout: p.keepout.clone(),
            });
        }
    }
    let borders: Vec<_> = page.panels.iter().filter(|p| p.border).map(|p| outline(&panels[&p.id].clip.0)).collect();
    if setup.border > 0.0 && !borders.is_empty() {
        items.push(Item::Shapes { paths: borders, stroke: Some(setup.border), fill: None });
    }

    for b in &page.balloons {
        let style = &project.book.styles[&b.style];
        let font = fonts.load(&style.font, &project.root)?;
        let size = style.size * Q * b.font_scale;
        let words = plain(&b.text);
        if words != b.text {
            warnings.push(format!("{}: ルビにはまだ対応していないので、読みを省いて描きます", b.id));
        }
        let block = text::vertical_block(&fonts.list[font], &words, size, style.line_height);
        if !block.missing.is_empty() {
            let chars: String = block.missing.iter().collect();
            warnings.push(format!("{}: 書体「{}」にない文字があります: {chars}", b.id, style.font));
        }

        let panel = &panels[&b.panel].frame;
        let center = panel.at(b.at);
        let radius = match b.size {
            Some([w, h]) => [w / 2.0, h / 2.0],
            None => balloon::auto_radius(b.shape, &block, size),
        };
        if !balloon::contains(b.shape, radius, &block) {
            warnings.push(format!(
                "{}: 文字がフキダシからはみ出しています。size を省くか、font_scale を下げてください",
                b.id
            ));
        }
        if let Some(body) = balloon::body(b.shape, center, radius) {
            let mut paths = vec![body];
            if let Some(tip) = b.tail_to {
                match balloon::tail(b.shape, center, radius, panel.at(tip)) {
                    Some(t) => paths.push(t),
                    None => warnings.push(format!("{}: しっぽの先がフキダシの中にあるため、しっぽを描けません", b.id)),
                }
            }
            items.push(Item::Shapes { paths, stroke: Some(OUTLINE), fill: Some(WHITE) });
        }
        let glyphs: Vec<_> = block
            .glyphs
            .iter()
            .map(|g| crate::scene::Glyph { origin: [g.origin[0] + center[0], g.origin[1] + center[1]], ..*g })
            .collect();

        let [w, h] = setup.size;
        let (l, t) = (center[0] - block.width / 2.0, center[1] - block.height / 2.0);
        if l < SAFE || t < SAFE || l + block.width > w - SAFE || t + block.height > h - SAFE {
            warnings
                .push(format!("{}: 文字がページの端から{SAFE}mm以内にあります。裁断で切れるおそれがあります", b.id));
        }
        items.push(Item::Glyphs { font, glyphs, outline: style.outline });
    }
    Ok(Scene { size: setup.size, bleed: setup.bleed, items, fonts, warnings })
}

fn outline(points: &[layout::Point]) -> Vec<Segment> {
    let mut out: Vec<_> = points.iter().map(|p| Segment::Line(*p)).collect();
    if let Some(first) = points.first() {
        out[0] = Segment::Move(*first);
    }
    out.push(Segment::Close);
    out
}

/// 青空文庫形式のルビ（｜漢字《かんじ》）から読みを取り除く
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('《') {
        let Some(close) = rest[open..].find('》') else { break };
        out.push_str(&rest[..open].replacen('｜', "", 1));
        rest = &rest[open + close + '》'.len_utf8()..];
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::plain;

    #[test]
    fn ruby_is_removed_until_it_is_supported() {
        assert_eq!(plain("｜麺《めん》がのびる"), "麺がのびる");
        assert_eq!(plain("a《b"), "a《b");
        assert_eq!(plain("ふつうの文"), "ふつうの文");
    }
}
