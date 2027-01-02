//! 印刷用に書き出すときだけの検査。画像の色を見るので、`komagumi-core` ではなくここで行う。

use komagumi_core::trf;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

use komagumi_core::Scene;
use komagumi_core::diagnostic::{Diagnostic, Rule};
use komagumi_core::fit::Fit;
use komagumi_core::scene::Item;

use crate::{gray, load};

/// 白黒の線がぼけて見え始める目安
pub const MIN_DPI: f32 = 350.0;
/// これだけあれば十分な目安
const ENOUGH: f32 = 600.0;

/// 印刷するには粗いか。`check` と同じ目安で決める
pub fn coarse(path: &Path, fit: &Fit) -> bool {
    let dpi = fit.dpi().round();
    dpi < komagumi_core::check::MIN_DPI || (dpi < MIN_DPI && is_mono(path))
}

/// 印刷するときだけの注意を、`scene.diagnostics` に足す。白黒の絵が粗いという注意は、画面で読むための注意と置き換える
pub fn check(scene: &mut Scene) {
    check_for(scene, None);
}

/// `least` は、色のある絵にも求める解像度（dpi）
pub fn check_for(scene: &mut Scene, least: Option<f32>) {
    let mut found = Vec::new();
    for item in &scene.items {
        let Item::Image { panel, path, fit, .. } = item else { continue };
        let dpi = fit.dpi();
        if dpi.round() >= MIN_DPI || !is_mono(path) {
            if let Some(least) = least.filter(|least| dpi.round() < *least) {
                let [w, h] = fit.image.map(|v| (v * least / dpi - 0.01).ceil());
                found.push(Diagnostic::new(
                    Rule::LowResolution,
                    panel,
                    trf!(
                        "提出先の規定より画像解像度が低くなっています（仕上がりで約{dpi:.0}dpi、規定は{least:.0}dpi以上）",
                        "Image resolution is below the target requirement (about {dpi:.0} dpi at print size; at least {least:.0} dpi required)"
                    ),
                    trf!(
                        "コマを小さくするか、{w:.0}×{h:.0}px以上の画像に差し替えてください",
                        "Shrink the panel, or replace the image with one at least {w:.0} x {h:.0} px"
                    ),
                ));
            }
            continue;
        }
        let [w, h] = fit.image.map(|v| (v * MIN_DPI / dpi - 0.01).ceil());
        found.push(Diagnostic::new(
            Rule::LowResolution,
            panel,
            trf!(
                "印刷時にモノクロ線画がぼやけるおそれがあります（仕上がりで約{dpi:.0}dpi、\
                 目安は{MIN_DPI:.0}dpi以上、推奨{ENOUGH:.0}dpi）",
                "Black-and-white line art may look blurry in print (about {dpi:.0} dpi at print size; at least {MIN_DPI:.0} dpi needed, {ENOUGH:.0} dpi recommended)"
            ),
            trf!(
                "コマを小さくするか、{w:.0}×{h:.0}px以上の画像に差し替えてください。電子表示のみの場合はそのままで問題ありません",
                "Shrink the panel, or replace the image with one at least {w:.0} x {h:.0} px. Safe to ignore for screen-only viewing"
            ),
        ));
    }
    scene.diagnostics.retain(|d| d.rule != Rule::LowResolution || found.iter().all(|f| f.target != d.target));
    scene.diagnostics.extend(found);
    scene.diagnostics.append(&mut scene.for_print);
}

/// 白黒の絵か。画面では同じ絵を何度も調べるので、ファイルが変わるまで覚えておく。読めない画像は、描くときにエラーになる
fn is_mono(path: &Path) -> bool {
    type Key = (PathBuf, u64, Option<SystemTime>);
    static KNOWN: Mutex<Option<HashMap<Key, bool>>> = Mutex::new(None);
    let Ok(meta) = std::fs::metadata(path) else { return false };
    let key = (path.to_owned(), meta.len(), meta.modified().ok());
    let known = || KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(found) = known().as_ref().and_then(|k| k.get(&key)).copied() {
        return found;
    }
    let found = load(path).is_ok_and(|image| gray(&image).is_some());
    known().get_or_insert_default().insert(key, found);
    found
}
