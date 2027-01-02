//! 画面の書体、色、アイコンと、何か所かで使う部品。

use std::path::Path;
use std::sync::Arc;

use eframe::egui::{
    self, Button, Color32, CornerRadius, FontFamily, IntoAtoms, Response, RichText, Stroke, Ui, Vec2, vec2,
};
pub use egui_phosphor::regular as icons;
use komagumi_core::font::Fonts;
use komagumi_core::locale::english;
use komagumi_core::manuscript::{Edge, Language, Shape};
use komagumi_core::scene::flatten;
use komagumi_core::{balloon, tr};
use skrifa::instance::{LocationRef, Size};
use skrifa::{FontRef, MetadataProvider};

/// 選んだものと、主なボタンの色
pub const PICKED: Color32 = Color32::from_rgb(40, 110, 220);

/// 画面の文字に使う書体。漢字が中国語の字形になるのを防ぐため、日本語の書体を先に指定する
// 訳さない：ファイル名
const FONTS: &[&str] = &[
    r"C:\Windows\Fonts\YuGothM.ttc",
    r"C:\Windows\Fonts\meiryo.ttc",
    "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
];

const ICONS: &str = "icons";

/// ウィンドウと初期画面に使うアプリアイコン（128×128 RGBA PNG）
const APP_ICON: &[u8] = include_bytes!("../assets/icon.png");

fn decode_app_icon() -> (u32, u32, Vec<u8>) {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(APP_ICON));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().expect("bundled icon.png header");
    let mut rgba = vec![0; reader.output_buffer_size().expect("icon.png buffer size")];
    let info = reader.next_frame(&mut rgba).expect("bundled icon.png frame");
    rgba.truncate(info.buffer_size());
    (info.width, info.height, rgba)
}

/// ウィンドウのタイトルバーやタスクバーに使うアイコン
pub fn app_icon() -> egui::IconData {
    let (width, height, rgba) = decode_app_icon();
    egui::IconData { rgba, width, height }
}

/// 初期画面に並べるアプリアイコンの画像
pub fn app_icon_image() -> egui::ColorImage {
    let (width, height, rgba) = decode_app_icon();
    egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &rgba)
}

/// 書体と見た目を決める
pub fn install(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut names = Vec::new();
    let system = FONTS.iter().find_map(|path| std::fs::read(path).ok());
    // OSに上の書体がなくても読めるように、内蔵の書体を最後に足す
    let mut builtin = Fonts::default();
    let builtin = builtin.load("gothic", Path::new("")).ok().map(|i| builtin.list[i].data.to_vec());
    for (name, data) in [("system", system), ("gothic", builtin)] {
        if let Some(data) = data {
            // 内蔵の書体は、ほかの書体の行に混ざって使われるので、動かさない
            let down = if name == "system" { centered(&data, '国') } else { 0.0 };
            let tweak = egui::FontTweak { y_offset_factor: down, ..Default::default() };
            fonts.font_data.insert(name.into(), Arc::new(egui::FontData::from_owned(data).tweak(tweak)));
            names.push(name);
        }
    }
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        let list = fonts.families.entry(family).or_default();
        for name in &names {
            let at = if *name == "system" { 0 } else { list.len() };
            list.insert(at, (*name).into());
        }
    }
    // アイコンの字形は、ほかの書体が別の字に使うことのある番号にある。混ざらないよう、別の書体として使う
    let data = egui::FontData::from_static(egui_phosphor::Variant::Regular.font_bytes());
    fonts.font_data.insert(ICONS.into(), Arc::new(data));
    fonts.families.insert(FontFamily::Name(ICONS.into()), vec![ICONS.into()]);
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Light);
    ctx.all_styles_mut(|s| {
        // Windowsでは初めの設定だと、変換中の今の文節を見分けられない
        s.visuals.ime_composition.legacy_visuals = false;
        s.spacing.button_padding = vec2(8.0, 4.0);
        s.spacing.item_spacing = vec2(6.0, 6.0);
        s.spacing.interact_size.y = 26.0;
        s.visuals.selection.bg_fill = Color32::from_rgb(207, 224, 250);
        s.visuals.selection.stroke = Stroke::new(1.0, Color32::from_rgb(20, 70, 160));
        let widgets = &mut s.visuals.widgets;
        for w in [&mut widgets.inactive, &mut widgets.hovered, &mut widgets.active, &mut widgets.open] {
            w.corner_radius = CornerRadius::same(6);
        }
        // 押せるものだと分かるように、縁を付けて地から浮かせる
        widgets.inactive.weak_bg_fill = Color32::WHITE;
        widgets.inactive.bg_fill = Color32::from_gray(226);
        widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_gray(200));
    });
}

/// 字 `c` の真ん中を、行の真ん中にそろえるために下げる量（文字の大きさに対する割合）。
/// 行の下側に空きを持つ書体（游ゴシックなど）があり、そのままではアイコンと上下にずれる
fn centered(data: &[u8], c: char) -> f32 {
    let measure = || {
        let face = FontRef::from_index(data, 0).ok()?;
        let (size, place) = (Size::new(1.0), LocationRef::default());
        let line = face.metrics(size, place);
        let ink = face.glyph_metrics(size, place).bounds(face.charmap().map(c)?)?;
        let height = line.ascent - line.descent + line.leading;
        Some(height / 2.0 - (line.ascent - (ink.y_min + ink.y_max) / 2.0))
    };
    measure().unwrap_or(0.0)
}

pub fn icon(code: &str) -> RichText {
    RichText::new(code).family(FontFamily::Name(ICONS.into())).size(17.0)
}

/// 絵だけのボタン。何をするかは、重ねたときに出す
pub fn tool(ui: &mut Ui, code: &str, about: &str, enabled: bool) -> Response {
    tool_of(ui, 28.0, code, about, enabled)
}

/// 狭い所に並べる、幅を決めたボタン
pub fn tool_of(ui: &mut Ui, width: f32, code: &str, about: &str, enabled: bool) -> Response {
    let button = ui.add_enabled(enabled, Button::new(icon(code)).min_size(vec2(width, 28.0)));
    button.on_hover_text(about).on_disabled_hover_text(about)
}

/// アイコンと名前のボタン。`named` が `false` なら、絵だけにする
pub fn named<'a>(code: &str, name: &'a str, named: bool) -> Button<'a> {
    if named { Button::new((icon(code), name)) } else { Button::new(icon(code)).min_size(vec2(28.0, 0.0)) }
}

/// その場で一番よく使うボタン。名前が空なら、絵だけにする
pub fn primary<'a>(code: &str, name: &str) -> Button<'a> {
    let white = |t: RichText| t.color(Color32::WHITE);
    let button = if name.is_empty() {
        Button::new(white(icon(code)))
    } else {
        Button::new((white(icon(code)), white(RichText::new(name.to_owned()))))
    };
    button.fill(PICKED)
}

/// 右の欄の見出し
pub fn section(ui: &mut Ui, code: &str, name: &str) {
    ui.add_space(8.0);
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(icon(code).color(PICKED));
        ui.label(RichText::new(name).strong());
    });
}

/// 四角の上下左右に並べたボタン。`on` は選んである辺、`usable` は選べる辺。押した辺を返す
pub fn edges(ui: &mut Ui, salt: &str, on: &[Edge], usable: &[Edge]) -> Option<Edge> {
    // 英語の「Bottom」は、日本語の幅に収まらない
    let wide = if english() { 82.0 } else { 54.0 };
    let mut chosen = None;
    let mut side = |ui: &mut Ui, edge: Edge| {
        let (code, name) = match edge {
            Edge::Top => (icons::ARROW_UP, tr!("上", "Top")),
            Edge::Bottom => (icons::ARROW_DOWN, tr!("下", "Bottom")),
            Edge::Left => (icons::ARROW_LEFT, tr!("左", "Left")),
            Edge::Right => (icons::ARROW_RIGHT, tr!("右", "Right")),
        };
        let button = Button::new((icon(code), name)).selected(on.contains(&edge)).min_size(vec2(wide, 26.0));
        if ui.add_enabled(usable.contains(&edge), button).clicked() {
            chosen = Some(edge);
        }
    };
    egui::Grid::new(salt).spacing(vec2(4.0, 4.0)).min_col_width(wide).show(ui, |ui| {
        ui.label("");
        side(ui, Edge::Top);
        ui.end_row();
        side(ui, Edge::Left);
        let frame = egui::Frame::new().stroke(Stroke::new(1.0, Color32::GRAY)).fill(Color32::WHITE);
        frame.show(ui, |ui| {
            ui.add_sized([wide - 2.0, 24.0], egui::Label::new(RichText::new(tr!("コマ", "Panel")).weak()))
        });
        side(ui, Edge::Right);
        ui.end_row();
        ui.label("");
        side(ui, Edge::Bottom);
        ui.end_row();
    });
    chosen
}

/// 辺を足すか外す。並びは、いつも同じ順にする
pub fn toggled(on: &[Edge], edge: Edge) -> Vec<Edge> {
    let all = [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right];
    all.into_iter().filter(|e| on.contains(e) != (*e == edge)).collect()
}

/// 作品の言葉の名前と、選んだときの組み方
pub fn language(language: Language) -> (&'static str, &'static str) {
    match language {
        Language::Ja => (tr!("日本語", "Japanese"), tr!("縦書き・右開き", "Vertical text, reads right to left")),
        Language::En => (
            tr!("英語", "English"),
            tr!(
                "横書き・左開き（アメコミ用フォント・判型）",
                "Horizontal text, reads left to right (comic fonts and page size)"
            ),
        ),
    }
}

/// フキダシの形の名前と、使いどころ
pub fn shape_names() -> [(Shape, &'static str, &'static str); 7] {
    [
        (Shape::Ellipse, tr!("楕円", "Ellipse"), tr!("通常のセリフ", "Normal speech")),
        (Shape::Box, tr!("四角", "Box"), tr!("ナレーション・モノローグ", "Narration, captions")),
        (Shape::Burst, tr!("トゲ", "Burst"), tr!("叫び・強調", "Shouting, emphasis")),
        (Shape::Cloud, tr!("雲", "Cloud"), tr!("心の声・考え事", "Thoughts")),
        (Shape::Wavy, tr!("ゆれ", "Wavy"), tr!("脱力・震え声", "Weak or trembling voice")),
        (Shape::Flash, tr!("フラッシュ", "Flash"), tr!("強い驚き（ウニフラッシュ）", "Strong surprise")),
        (Shape::None, tr!("文字のみ", "Text only"), tr!("描き文字・タイトル", "Sound effects, titles")),
    ]
}

/// フキダシの形を、本物と同じ計算で描いて並べる。選んだ形を返す
pub fn shapes(ui: &mut Ui, now: impl Into<Option<Shape>>) -> Option<Shape> {
    let now = now.into();
    const SIZE: Vec2 = vec2(56.0, 54.0);
    /// 絵の中での、1mmの長さ
    const MM: f32 = 1.5;
    let mut chosen = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(4.0);
        for (shape, name, about) in shape_names() {
            let (rect, response) = ui.allocate_exact_size(SIZE, egui::Sense::click());
            let visuals = ui.style().interact_selectable(&response, Some(shape) == now);
            let fill = if Some(shape) == now { ui.visuals().selection.bg_fill } else { visuals.weak_bg_fill };
            let painter = ui.painter();
            painter.rect(rect, 6.0, fill, visuals.bg_stroke, egui::StrokeKind::Inside);
            let middle = rect.center_top() + vec2(0.0, 21.0);
            let place = |p: &[f32; 2]| middle + vec2(p[0], p[1]) * MM;
            let radius = if shape == Shape::Box { [12.0, 7.0] } else { [13.0, 9.0] };
            let ink = ui.visuals().strong_text_color();
            if let Some(body) = balloon::body(shape.into(), [0.0, 0.0], radius).filter(|_| shape != Shape::Flash) {
                let line = flatten(&body).0.iter().map(place).collect();
                painter.add(egui::Shape::closed_line(line, Stroke::new(1.3, ink)));
            }
            for ray in balloon::rays(shape.into(), [0.0, 0.0], radius, 0.9) {
                let points = flatten(&ray).0.iter().map(place).collect();
                painter.add(egui::Shape::convex_polygon(points, ink, Stroke::NONE));
            }
            let center = egui::Align2::CENTER_CENTER;
            let large = if shape == Shape::None { 20.0 } else { 9.0 };
            painter.text(middle, center, tr!("あ", "A"), egui::FontId::proportional(large), ink);
            painter.text(rect.center_bottom() - vec2(0.0, 9.0), center, name, egui::FontId::proportional(11.0), ink);
            if response.on_hover_text(about).clicked() && Some(shape) != now {
                chosen = Some(shape);
            }
        }
    });
    chosen
}

/// アイコンと名前のボタン
pub fn button<'a>(ui: &mut Ui, code: &str, name: impl IntoAtoms<'a>) -> Response {
    let mut atoms = name.into_atoms();
    atoms.push_left(icon(code));
    ui.button(atoms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_and_icons_share_the_middle_of_the_line() {
        // アイコンの書体は、もともと真ん中にそろっている
        let icon = egui_phosphor::Variant::Regular.font_bytes();
        assert_eq!(centered(icon, icons::SQUARE.chars().next().unwrap()), 0.0);

        let mut fonts = Fonts::default();
        let at = fonts.load("gothic", Path::new("")).unwrap();
        let data = &fonts.list[at].data;
        let down = centered(data, '国');
        let face = FontRef::from_index(data, 0).unwrap();
        let (size, place) = (Size::new(1.0), LocationRef::default());
        let line = face.metrics(size, place);
        let ink = face.glyph_metrics(size, place).bounds(face.charmap().map('国').unwrap()).unwrap();
        // 下げたあとは、字の上の空きと下の空きが同じになる
        let above = line.ascent - ink.y_max + down;
        let below = ink.y_min - line.descent + line.leading - down;
        assert!(down != 0.0 && (above - below).abs() < 1e-4, "{down} {above} {below}");

        // 読めない書体や、ない字では動かさない
        assert_eq!(centered(b"", '国'), 0.0);
        assert_eq!(centered(icon, '国'), 0.0);
    }

    #[test]
    fn bundled_app_icon_decodes_to_rgba() {
        let icon = app_icon();
        assert_eq!((icon.width, icon.height), (128, 128));
        assert_eq!(icon.rgba.len(), 128 * 128 * 4);
        let image = app_icon_image();
        assert_eq!(image.resolution(), [128, 128]);
    }
}
