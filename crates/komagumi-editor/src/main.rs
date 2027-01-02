//! 作品を画面で見て、セリフを直す。ファイルが書き換わると自動で読み直し、変わった場所を強調する。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod editing;
mod fixing;
mod ime;
mod loader;
mod look;
mod making;
mod moving;
mod play;
mod setting;
#[cfg(test)]
mod testing;
mod worker;

use std::path::{Path, PathBuf};

use eframe::egui;
use komagumi_core::manuscript::BOOK_FILE;
use komagumi_core::{locale, tr, trf};
use komagumi_render::Rendered;

/// `komagumi-editor [作品フォルダ]`。省略すると、今いるフォルダの作品を開く。`--version` で版を出す
fn main() -> eframe::Result {
    locale::start();
    let mut args = std::env::args_os().skip(1);
    let (mut root, mut shot, mut pick, mut play) = (None, None, None, None);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            // 開いた画面を画像に保存して閉じる（動作の確認用）
            Some("--shot") => shot = args.next().map(PathBuf::from),
            // 写真に撮る前に選ぶもの。`1:p1` か `1:p1/b1` の形。`book` か `styles.名前` なら、作品の設定を開く。
            // ほかに `history`、`spread`、`source`、`guides`
            Some("--pick") => pick = args.next().and_then(|a| a.into_string().ok()),
            // 台本のとおりに操作して閉じる（動作の確認用）。書き方は `play.rs`
            Some("--play") => {
                let script =
                    args.next().ok_or(tr!("台本のファイルを書いてください", "Specify a script file").to_owned());
                let read = script.and_then(|path| std::fs::read_to_string(path).map_err(|e| e.to_string()));
                match read.and_then(|script| play::Play::read(&script)) {
                    Ok(read) => play = Some(read),
                    Err(e) => {
                        eprintln!("{e}");
                        std::process::exit(2);
                    }
                }
            }
            Some("--version") => {
                println!("komagumi-editor {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            _ => root = Some(PathBuf::from(arg)),
        }
    }
    let root = root.or_else(|| Path::new(BOOK_FILE).exists().then(|| PathBuf::from(".")));
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(app::version())
            .with_inner_size([1180.0, 860.0])
            .with_min_inner_size([760.0, 480.0])
            .with_drag_and_drop(true)
            .with_icon(look::app_icon()),
        ..Default::default()
    };
    let quiet = shot.is_some() || play.is_some();
    let done = eframe::run_native(
        "komagumi",
        options,
        Box::new(|cc| {
            look::install(&cc.egui_ctx);
            let mut app = app::App::default();
            // 台本での操作が、使っている人の設定を変えないようにする
            app.tongue = app::Tongue::kept_in(locale::file().filter(|_| !quiet));
            if let Some(root) = &root {
                app.open(root, &cc.egui_ctx);
            }
            Ok(Box::new(Window { app, shot, pick, play, settled: 0 }))
        }),
    );
    if let (Err(e), false) = (&done, quiet) {
        // Windowsでは、ここで知らせないと何も出ずに終わる
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("komagumi")
            .set_description(trf!(
                "ウィンドウを開けませんでした。グラフィックドライバを更新してみてください。\n\n{e}",
                "The window could not be opened. Try updating your graphics driver.\n\n{e}"
            ))
            .show();
    }
    done
}

struct Window {
    app: app::App,
    shot: Option<PathBuf>,
    pick: Option<String>,
    play: Option<play::Play>,
    /// 絵がそろってから描いた回数
    settled: u32,
}

impl eframe::App for Window {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if let Some(play) = &mut self.play {
            // 前の操作の結果が画面に出るまで、次へ進まない
            self.settled = if self.app.ready() { self.settled + 1 } else { 0 };
            if self.settled > 2 {
                if let Some(path) = play.feed(raw, ctx.pixels_per_point()) {
                    shoot(ctx, path, false);
                } else if play.done() && self.settled > 30 {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            ctx.request_repaint();
        }
        self.app.receive_input(&mut raw.events);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.app.show(ui, Some(frame));
        if self.play.is_some() {
            // 使っている人のクリップボードを、書き換えないようにする
            ui.output_mut(|o| o.commands.retain(|c| !matches!(c, egui::OutputCommand::CopyText(_))));
        }
        if let Some(path) = &self.shot {
            self.settled += u32::from(self.app.ready());
            if self.settled == 1
                && let Some(pick) = self.pick.take()
            {
                match pick.split_once(':') {
                    Some((page, target)) => self.app.pick(ui.ctx(), page.parse().unwrap_or(1), target),
                    None => self.app.set_up(ui.ctx(), &pick),
                }
            }
            // 選んだものの絵が届くまで待つ
            if self.settled == 30 {
                shoot(ui.ctx(), path.clone(), true);
            }
            ui.ctx().request_repaint();
        }
    }
}

fn shoot(ctx: &egui::Context, path: PathBuf, close: bool) {
    let to_close = ctx.clone();
    ctx.request_screenshot(move |image| {
        let [width, height] = image.resolution().map(|v| v as u32);
        let rgb = image.pixels().iter().flat_map(|c| [c.r(), c.g(), c.b()]).collect();
        if let Err(e) = (Rendered { width, height, dpi: 96.0, rgb }).save_png(&path) {
            eprintln!("{e}");
        }
        if close {
            to_close.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    });
}
