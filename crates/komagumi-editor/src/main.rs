//! 作品を画面で見て、セリフを直す。ファイルが書き換わると自動で読み直し、変わった場所を強調する。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod editing;
mod fixing;
mod ime;
mod loader;
mod making;
mod moving;
#[cfg(test)]
mod testing;
mod worker;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui;
use komagumi_core::font::Fonts;
use komagumi_core::manuscript::BOOK_FILE;
use komagumi_render::Rendered;

/// 画面の文字に使う書体。漢字が中国語の字形になるのを防ぐため、日本語の書体を先に指定する
const FONTS: &[&str] = &[
    r"C:\Windows\Fonts\YuGothM.ttc",
    r"C:\Windows\Fonts\meiryo.ttc",
    "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
];

/// `komagumi-editor [作品フォルダ]`。省略すると、今いるフォルダの作品を開く。`--version` で版を出す
fn main() -> eframe::Result {
    let mut args = std::env::args_os().skip(1);
    let (mut root, mut shot) = (None, None);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            // 開いた画面を画像に保存して閉じる（動作の確認用）
            Some("--shot") => shot = args.next().map(PathBuf::from),
            Some("--version") => {
                println!("komagumi-editor {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            _ => root = Some(PathBuf::from(arg)),
        }
    }
    let root = root.or_else(|| Path::new(BOOK_FILE).exists().then(|| PathBuf::from(".")));
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1100.0, 860.0]).with_drag_and_drop(true),
        ..Default::default()
    };
    let quiet = shot.is_some();
    let done = eframe::run_native(
        "komagumi",
        options,
        Box::new(|cc| {
            set_font(&cc.egui_ctx);
            cc.egui_ctx.set_theme(egui::Theme::Light);
            // Windowsでは初めの設定だと、変換中の今の文節を見分けられない
            cc.egui_ctx.all_styles_mut(|s| s.visuals.ime_composition.legacy_visuals = false);
            let mut app = app::App::default();
            if let Some(root) = &root {
                app.open(root, &cc.egui_ctx);
            }
            Ok(Box::new(Window { app, shot, settled: 0 }))
        }),
    );
    if let (Err(e), false) = (&done, quiet) {
        // Windowsでは、ここで知らせないと何も出ずに終わる
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("komagumi")
            .set_description(format!(
                "画面を開けませんでした。グラフィックのドライバーを新しくしてみてください。\n\n{e}"
            ))
            .show();
    }
    done
}

struct Window {
    app: app::App,
    shot: Option<PathBuf>,
    /// 絵がそろってから描いた回数
    settled: u32,
}

impl eframe::App for Window {
    fn raw_input_hook(&mut self, _: &egui::Context, raw: &mut egui::RawInput) {
        self.app.receive_input(&mut raw.events);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.app.show(ui, Some(frame));
        if let Some(path) = &self.shot {
            self.settled += u32::from(self.app.ready());
            if self.settled == 10 {
                shoot(ui.ctx(), path.clone());
            }
            ui.ctx().request_repaint();
        }
    }
}

fn shoot(ctx: &egui::Context, path: PathBuf) {
    let to_close = ctx.clone();
    ctx.request_screenshot(move |image| {
        let [width, height] = image.resolution().map(|v| v as u32);
        let rgb = image.pixels().iter().flat_map(|c| [c.r(), c.g(), c.b()]).collect();
        if let Err(e) = (Rendered { width, height, dpi: 96.0, rgb }).save_png(&path) {
            eprintln!("{e}");
        }
        to_close.send_viewport_cmd(egui::ViewportCommand::Close);
    });
}

fn set_font(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut names = Vec::new();
    let system = FONTS.iter().find_map(|path| std::fs::read(path).ok());
    // OSに上の書体がなくても読めるように、内蔵の書体を最後に足す
    let mut builtin = Fonts::default();
    let builtin = builtin.load("gothic", Path::new("")).ok().map(|i| builtin.list[i].data.to_vec());
    for (name, data) in [("system", system), ("gothic", builtin)] {
        if let Some(data) = data {
            fonts.font_data.insert(name.into(), Arc::new(egui::FontData::from_owned(data)));
            names.push(name);
        }
    }
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        let list = fonts.families.entry(family).or_default();
        for name in &names {
            let at = if *name == "system" { 0 } else { list.len() };
            list.insert(at, (*name).into());
        }
    }
    ctx.set_fonts(fonts);
}
