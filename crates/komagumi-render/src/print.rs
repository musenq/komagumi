//! 印刷用に書き出すときだけの検査。画像の色を見るので、`komagumi-core` ではなくここで行う。

use std::collections::HashMap;

use komagumi_core::Scene;
use komagumi_core::diagnostic::{Diagnostic, Rule};
use komagumi_core::scene::Item;

use crate::{gray, load};

/// 白黒の線がぼけて見え始める目安
pub const MIN_DPI: f32 = 350.0;
/// これだけあれば十分な目安
const ENOUGH: f32 = 600.0;

/// 白黒の絵が粗ければ、注意を `scene.diagnostics` に足す。画面で読むための注意は、これに置き換える
pub fn check(scene: &mut Scene) {
    let mut mono = HashMap::new();
    let mut found = Vec::new();
    for item in &scene.items {
        let Item::Image { panel, path, fit, .. } = item else { continue };
        let dpi = fit.dpi();
        // 読めない画像は、描くときにエラーになる
        let is_mono = || load(path).is_ok_and(|image| gray(&image).is_some());
        if dpi.round() >= MIN_DPI || !*mono.entry(path).or_insert_with(is_mono) {
            continue;
        }
        let [w, h] = fit.image.map(|v| (v * MIN_DPI / dpi - 0.01).ceil());
        found.push(Diagnostic::new(
            Rule::LowResolution,
            panel,
            format!(
                "印刷すると、白黒の絵の線がぼけて見えるおそれがあります（仕上がりで約{dpi:.0}dpi、\
                 目安は{MIN_DPI:.0}dpi以上、できれば{ENOUGH:.0}dpi）"
            ),
            format!("コマを小さくするか、{w:.0}×{h:.0}px以上の画像に替えてください。画面で読むだけなら、このままで構いません"),
        ));
    }
    scene.diagnostics.retain(|d| d.rule != Rule::LowResolution || found.iter().all(|f| f.target != d.target));
    scene.diagnostics.extend(found);
}
