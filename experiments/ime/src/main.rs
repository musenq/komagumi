//! 日本語入力の試作。右でセリフを打つと、左のページに本体と同じ組版で出る
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod page;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use eframe::egui;

/// 画面の文字に使う書体。漢字が中国語の字形になるのを防ぐため、日本語の書体を先に指定する
const FONTS: &[&str] = &[
    r"C:\Windows\Fonts\YuGothM.ttc",
    r"C:\Windows\Fonts\meiryo.ttc",
    "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
];

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1150.0, 860.0]),
        ..Default::default()
    };
    eframe::run_native(
        "komagumi 日本語入力の試作",
        options,
        Box::new(|cc| {
            set_font(&cc.egui_ctx);
            cc.egui_ctx.set_theme(egui::Theme::Light);
            // Windowsでは初めの設定だと、変換中の今の文節を見分けられない
            cc.egui_ctx.all_styles_mut(|s| s.visuals.ime_composition.legacy_visuals = false);
            Ok(Box::new(app::App::new()))
        }),
    )
}

/// 見つからなければ、eguiがOSの書体から探す
fn set_font(ctx: &egui::Context) {
    let Some(data) = FONTS.iter().find_map(|path| std::fs::read(path).ok()) else { return };
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert("japanese".into(), Arc::new(egui::FontData::from_owned(data)));
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        fonts.families.entry(family).or_default().insert(0, "japanese".into());
    }
    ctx.set_fonts(fonts);
}
