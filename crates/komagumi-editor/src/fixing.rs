//! 検査結果の「直し方の候補」を、画面から選んで使う。

use std::path::Path;

use komagumi_core::Project;
use komagumi_core::edit::{ApplyError, Edit, Request, apply_request};
use komagumi_core::manuscript::Language;
use serde_json::Value;

/// ボタンに出す言葉。何がどう変わるかを、原稿の書き方を知らなくても分かるように書く
pub fn label(edit: &Edit) -> String {
    let (target, values) = match edit {
        Edit::Set { target, values } => (target, values),
        Edit::Move { target, before: Some(before), .. } => return format!("{target} を {before} より先に読む順に変更"),
        Edit::Move { target, after: Some(after), .. } => return format!("{target} を {after} の次に読む順に変更"),
        Edit::Move { target, .. } => return format!("{target} の順番を変更"),
        Edit::Remove { target } => return format!("{target} を削除"),
        Edit::Add { .. } => return "追加".into(),
    };
    let parts: Vec<_> = values
        .iter()
        .map(|(key, value)| match (key.as_str(), value.as_array().map(Vec::as_slice)) {
            ("at", _) => "の位置を調整".to_owned(),
            ("size", Some([w, h])) => format!("のサイズを {w}×{h}mm に変更"),
            ("font_scale", _) => format!("の文字倍率を {value} に変更"),
            ("tail_to", _) if value.is_null() => "のしっぽを削除".into(),
            ("tail_to", _) => "のしっぽの先端を調整".into(),
            ("focus", _) => "の画像位置を調整".into(),
            ("zoom", _) => format!("の拡大率を {value} に変更"),
            ("cutout", _) => figure(value),
            ("clip", _) if value.is_null() => "の枠内クリップを解除".into(),
            ("bleed", Some(edges)) => format!("の断ち切りを {} のみに変更", sides(edges)),
            ("bleed", _) => "の断ち切りを解除".into(),
            ("gutter", _) => {
                format!("のコマ間隔を段 {}mm・横 {}mm に変更", value["rows"], value["panels"])
            }
            _ => format!("の {key} を {value} に変更"),
        })
        .collect();
    let target = if target == "layout" { "ページ" } else { target };
    format!("{target}{}", parts.join("、"))
}

/// 枠から飛び出す人物の置き方
fn figure(value: &Value) -> String {
    let edges = value["edges"].as_array().map(Vec::as_slice).unwrap_or_default();
    let height = value["height"].as_f64().map(|h| format!("・高さ {:.0}%", h * 100.0)).unwrap_or_default();
    if edges.is_empty() {
        return format!(
            "の飛び出し画像を枠内に収める{}",
            height.replace("・", "（") + if height.is_empty() { "" } else { "）" }
        );
    }
    format!("の飛び出し辺を {}{height} に変更", sides(edges))
}

fn sides(edges: &[Value]) -> String {
    let name = |e: &Value| match e.as_str() {
        Some("top") => "上",
        Some("bottom") => "下",
        Some("left") => "左",
        _ => "右",
    };
    edges.iter().map(name).collect::<Vec<_>>().join("と")
}

/// `version` のときに出た候補を使う。そのあとで原稿が変わっていたら断る
pub fn apply((root, edition): (&Path, Option<Language>), page: u32, version: &str, edit: &Edit) -> Result<(), String> {
    let project = Project::open_as(root, edition).map_err(|e| e.to_string())?;
    let request = Request { version: version.to_owned(), edits: vec![edit.clone()] };
    match apply_request(&project, page, &request, false) {
        Ok(_) => Ok(()),
        Err(ApplyError::Stale { .. }) => Err(CHANGED.into()),
        Err(ApplyError::Failed(e)) => Err(e.to_string()),
    }
}

pub const CHANGED: &str = "ページが更新されたため再検査しました。修正案を選び直してください";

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
}
