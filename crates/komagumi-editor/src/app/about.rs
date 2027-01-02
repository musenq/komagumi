//! 使っている komagumi の版。

use super::*;

/// 版の番号。配布したものでなければ、どこから作ったか分かるよう、コミットの番号も付ける（`build.rs`）
const VERSION: &str = env!("KOMAGUMI_EDITOR_VERSION");

/// ウィンドウの題名にも使う
pub fn version() -> String {
    format!("komagumi {VERSION}")
}

/// 版を小さく出す。押すとコピーする
pub(super) fn version_line(ui: &mut egui::Ui) {
    let version = version();
    let line = ui.add(egui::Button::new(RichText::new(&version).weak()).frame(false));
    let about = tr!("使用中のバージョンです（クリックでコピー）", "The version you are using (click to copy)");
    if line.on_hover_text(about).clicked() {
        ui.ctx().copy_text(version);
    }
}
