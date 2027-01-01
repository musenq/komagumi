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
        Edit::Move { target, before: Some(before), .. } => return format!("{target} を {before} より先に読む順にする"),
        Edit::Move { target, after: Some(after), .. } => return format!("{target} を {after} の次に読む順にする"),
        Edit::Move { target, .. } => return format!("{target} の順番を変える"),
        Edit::Remove { target } => return format!("{target} を消す"),
        Edit::Add { .. } => return "足す".into(),
    };
    let parts: Vec<_> = values
        .iter()
        .map(|(key, value)| match (key.as_str(), value.as_array().map(Vec::as_slice)) {
            ("at", _) => "を動かす".to_owned(),
            ("size", Some([w, h])) => format!("の大きさを {w}×{h}mm にする"),
            ("font_scale", _) => format!("の文字の倍率を {value} にする"),
            ("tail_to", _) if value.is_null() => "のしっぽを消す".into(),
            ("tail_to", _) => "のしっぽの先を動かす".into(),
            ("focus", _) => "の絵の見せる位置を動かす".into(),
            ("zoom", _) => format!("の絵の拡大率を {value} にする"),
            ("cutout", _) => figure(value),
            ("clip", _) if value.is_null() => "を枠の外へも出す".into(),
            ("bleed", Some(edges)) => format!("の断ち切りを {} だけにする", sides(edges)),
            ("bleed", _) => "の断ち切りをやめる".into(),
            ("gutter", _) => {
                format!("の空白を、段の間 {}mm、横のコマの間 {}mm にする", value["rows"], value["panels"])
            }
            _ => format!("の {key} を {value} にする"),
        })
        .collect();
    let target = if target == "layout" { "ページ" } else { target };
    format!("{target} {}", parts.join("、"))
}

/// 枠から飛び出す人物の置き方
fn figure(value: &Value) -> String {
    let edges = value["edges"].as_array().map(Vec::as_slice).unwrap_or_default();
    let height = value["height"].as_f64().map(|h| format!("、高さを {:.0}%", h * 100.0)).unwrap_or_default();
    if edges.is_empty() {
        return format!("の人物を、枠の中だけに描く{}", height.replace("高さを", "高さは"));
    }
    format!("の人物が飛び出す辺を {}{height} にする", sides(edges))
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

pub const CHANGED: &str = "ページの内容が変わったので、検査し直しました。直し方を選び直してください";

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn labels_say_what_will_happen() {
        for (edit, expected) in [
            (json!({"op": "set", "target": "b1", "at": [0.2, 0.3]}), "b1 を動かす"),
            (json!({"op": "set", "target": "b1", "size": [30.5, 42]}), "b1 の大きさを 30.5×42mm にする"),
            (json!({"op": "set", "target": "b1", "font_scale": 0.85}), "b1 の文字の倍率を 0.85 にする"),
            (json!({"op": "set", "target": "b1", "tail_to": null}), "b1 のしっぽを消す"),
            (json!({"op": "set", "target": "b1", "clip": null}), "b1 を枠の外へも出す"),
            (json!({"op": "set", "target": "b1", "tail_to": [0.1, 0.2]}), "b1 のしっぽの先を動かす"),
            (
                json!({"op": "set", "target": "p1", "cutout": {"image": "a.png", "edges": ["top", "left"], "height": 1.5}}),
                "p1 の人物が飛び出す辺を 上と左、高さを 150% にする",
            ),
            (json!({"op": "set", "target": "p1", "cutout": {"image": "a.png"}}), "p1 の人物を、枠の中だけに描く"),
            (json!({"op": "set", "target": "p1", "bleed": ["top", "left"]}), "p1 の断ち切りを 上と左 だけにする"),
            (json!({"op": "set", "target": "p1", "bleed": null}), "p1 の断ち切りをやめる"),
            (
                json!({"op": "set", "target": "layout", "gutter": {"rows": 6, "panels": 2.5}}),
                "ページ の空白を、段の間 6mm、横のコマの間 2.5mm にする",
            ),
            (json!({"op": "move", "target": "b2", "before": "b1"}), "b2 を b1 より先に読む順にする"),
        ] {
            assert_eq!(label(&serde_json::from_value(edit).unwrap()), expected);
        }
    }
}
