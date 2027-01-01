//! 検査結果の「直し方の候補」を、画面から選んで使う。

use std::path::Path;

use komagumi_core::Project;
use komagumi_core::edit::{ApplyError, Edit, Request, apply_request};
use komagumi_core::manuscript::Language;
use komagumi_core::{tr, trf};
use serde_json::Value;

/// ボタンに出す言葉。何がどう変わるかを、原稿の書き方を知らなくても分かるように書く
pub fn label(edit: &Edit) -> String {
    let (target, values) = match edit {
        Edit::Set { target, values } => (target, values),
        Edit::Move { target, before: Some(before), .. } => {
            return trf!("{target} を {before} より先に読む順に変更", "Read {target} before {before}");
        }
        Edit::Move { target, after: Some(after), .. } => {
            return trf!("{target} を {after} の次に読む順に変更", "Read {target} right after {after}");
        }
        Edit::Move { target, .. } => return trf!("{target} の順番を変更", "Change the order of {target}"),
        Edit::Remove { target } => return trf!("{target} を削除", "Delete {target}"),
        Edit::Add { .. } => return tr!("追加", "Add").into(),
    };
    let parts: Vec<_> = values
        .iter()
        .map(|(key, value)| match (key.as_str(), value.as_array().map(Vec::as_slice)) {
            ("at", _) => tr!("の位置を調整", "adjust the position").to_owned(),
            ("size", Some([w, h])) => trf!("のサイズを {w}×{h}mm に変更", "set the size to {w} x {h} mm"),
            ("font_scale", _) => trf!("の文字倍率を {value} に変更", "set the text scale to {value}"),
            ("tail_to", _) if value.is_null() => tr!("のしっぽを削除", "remove the tail").into(),
            ("tail_to", _) => tr!("のしっぽの先端を調整", "adjust the tip of the tail").into(),
            ("focus", _) => tr!("の画像位置を調整", "adjust the image position").into(),
            ("zoom", _) => trf!("の拡大率を {value} に変更", "set the zoom to {value}"),
            ("cutout", _) => figure(value),
            ("clip", _) if value.is_null() => tr!("の枠内クリップを解除", "stop clipping to the panel").into(),
            ("bleed", Some(edges)) => trf!("の断ち切りを {} のみに変更", "bleed only at {}", sides(edges)),
            ("bleed", _) => tr!("の断ち切りを解除", "remove the bleed").into(),
            ("gutter", _) => {
                trf!(
                    "のコマ間隔を段 {}mm・横 {}mm に変更",
                    "set the gutters to {} mm between rows and {} mm between panels",
                    value["rows"],
                    value["panels"]
                )
            }
            _ => trf!("の {key} を {value} に変更", "set {key} to {value}"),
        })
        .collect();
    let target = if target == "layout" { tr!("ページ", "Page") } else { target };
    trf!("{target}{}", "{target}: {}", parts.join(tr!("、", ", ")))
}

/// 枠から飛び出す人物の置き方
fn figure(value: &Value) -> String {
    let edges = value["edges"].as_array().map(Vec::as_slice).unwrap_or_default();
    let height = value["height"].as_f64().map(|h| format!("{:.0}%", h * 100.0));
    match (edges.is_empty(), height) {
        (true, None) => tr!("の飛び出し画像を枠内に収める", "keep the breakout image inside the panel").into(),
        (true, Some(height)) => trf!(
            "の飛び出し画像を枠内に収める（高さ {height}）",
            "keep the breakout image inside the panel (height {height})"
        ),
        (false, None) => trf!("の飛び出し辺を {} に変更", "let the breakout image cross {}", sides(edges)),
        (false, Some(height)) => trf!(
            "の飛び出し辺を {}・高さ {height} に変更",
            "let the breakout image cross {}, height {height}",
            sides(edges)
        ),
    }
}

fn sides(edges: &[Value]) -> String {
    let name = |e: &Value| match e.as_str() {
        Some("top") => tr!("上", "the top"),
        Some("bottom") => tr!("下", "the bottom"),
        Some("left") => tr!("左", "the left"),
        _ => tr!("右", "the right"),
    };
    edges.iter().map(name).collect::<Vec<_>>().join(tr!("と", " and "))
}

/// `version` のときに出た候補を使う。そのあとで原稿が変わっていたら断る
pub fn apply((root, edition): (&Path, Option<Language>), page: u32, version: &str, edit: &Edit) -> Result<(), String> {
    let project = Project::open_as(root, edition).map_err(|e| e.to_string())?;
    let request = Request { version: version.to_owned(), edits: vec![edit.clone()] };
    match apply_request(&project, page, &request, false) {
        Ok(_) => Ok(()),
        Err(ApplyError::Stale { .. }) => Err(changed().into()),
        Err(ApplyError::Failed(e)) => Err(e.to_string()),
    }
}

pub fn changed() -> &'static str {
    tr!(
        "ページが更新されたため再検査しました。修正案を選び直してください",
        "The page has changed, so it was checked again. Choose a fix from the new list"
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn labels_say_what_will_happen() {
        for (edit, expected) in [
            (json!({"op": "set", "target": "b1", "at": [0.2, 0.3]}), "b1の位置を調整"),
            (json!({"op": "set", "target": "b1", "size": [30.5, 42]}), "b1のサイズを 30.5×42mm に変更"),
            (json!({"op": "set", "target": "b1", "font_scale": 0.85}), "b1の文字倍率を 0.85 に変更"),
            (json!({"op": "set", "target": "b1", "tail_to": null}), "b1のしっぽを削除"),
            (json!({"op": "set", "target": "b1", "clip": null}), "b1の枠内クリップを解除"),
            (json!({"op": "set", "target": "b1", "tail_to": [0.1, 0.2]}), "b1のしっぽの先端を調整"),
            (
                json!({"op": "set", "target": "p1", "cutout": {"image": "a.png", "edges": ["top", "left"], "height": 1.5}}),
                "p1の飛び出し辺を 上と左・高さ 150% に変更",
            ),
            (json!({"op": "set", "target": "p1", "cutout": {"image": "a.png"}}), "p1の飛び出し画像を枠内に収める"),
            (json!({"op": "set", "target": "p1", "bleed": ["top", "left"]}), "p1の断ち切りを 上と左 のみに変更"),
            (json!({"op": "set", "target": "p1", "bleed": null}), "p1の断ち切りを解除"),
            (
                json!({"op": "set", "target": "layout", "gutter": {"rows": 6, "panels": 2.5}}),
                "ページのコマ間隔を段 6mm・横 2.5mm に変更",
            ),
            (json!({"op": "move", "target": "b2", "before": "b1"}), "b2 を b1 より先に読む順に変更"),
        ] {
            assert_eq!(label(&serde_json::from_value(edit).unwrap()), expected);
        }
    }

    #[test]
    fn labels_follow_the_screen_language() {
        let _here = komagumi_core::locale::Here::speak(Language::En);
        for (edit, expected) in [
            (
                json!({"op": "set", "target": "b1", "at": [0.2, 0.3], "size": [30.5, 42]}),
                "b1: adjust the position, set the size to 30.5 x 42 mm",
            ),
            (json!({"op": "set", "target": "p1", "bleed": ["top", "left"]}), "p1: bleed only at the top and the left"),
            (
                json!({"op": "set", "target": "p1", "cutout": {"image": "a.png", "edges": ["top"], "height": 1.5}}),
                "p1: let the breakout image cross the top, height 150%",
            ),
            (json!({"op": "move", "target": "b2", "before": "b1"}), "Read b2 before b1"),
        ] {
            assert_eq!(label(&serde_json::from_value(edit).unwrap()), expected);
        }
    }
}
