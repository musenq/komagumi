//! コマ割りのテンプレートの一覧。MCPの `get_layouts` で返す。原稿は書き換えない。

use std::path::Path;

use komagumi_core::adjust::Sheet;
use komagumi_core::edit::{Edit, version};
use komagumi_core::protect::is_locked;
use komagumi_core::templates::{self, Template, samples};
use komagumi_core::{Project, Scene, arrange, tr, trf};
use serde_json::{Value, json};

/// 一覧と、コマの形の見本。`page` があれば、そのページのコマを当てはめる編集命令も付ける
pub fn layouts(root: &Path, count: Option<usize>, page: Option<u32>) -> anyhow::Result<(Value, Option<Scene>)> {
    let project = Project::open(root)?;
    let all: Vec<_> = (1..).zip(templates::all()).collect();
    let most = all.iter().map(|(_, t)| t.count).max().unwrap_or_default();
    let mut about = json!({});
    let sheet = match page {
        Some(n) => {
            let source = project.page_source(n)?;
            about["page"] = n.into();
            about["version"] = version(&source).into();
            if is_locked(&source) {
                about["locked"] = true.into();
                about["note"] = tr!(
                    "このページは編集ロック中で、コマ割りを変えられないため、edits は返しません。変更が必要なら、ユーザーに理由を伝えてロック解除を依頼し、解除されてからもう一度 get_layouts を呼んでください",
                    "This page is locked, so its layout cannot be changed and no edits are returned. If a change is needed, explain why, ask the user to unlock the page, and call get_layouts again once it is unlocked"
                )
                .into();
                None
            } else {
                let parsed = project.parse_page(n, &source)?;
                Some(Sheet::new(&arrange(&project, &parsed)?, &parsed, &project.book.page, &source))
            }
        }
        None => None,
    };
    let chosen: Vec<_> = all.into_iter().filter(|(_, t)| count.is_none_or(|n| t.count == n)).collect();
    if chosen.is_empty() {
        about["note"] = trf!(
            "テンプレートは1〜{most}コマです。ほかのコマ数は、近いものを参考に layout の rows を直接書くか、ページを分けてください",
            "Templates cover 1 to {most} panels. For other counts, write layout rows directly based on a similar template, or split the page"
        )
        .into();
    }
    let kept = sheet.as_ref().map_or(0, Sheet::kept);
    if kept > 0 && chosen.iter().any(|(_, t)| t.count < kept) {
        about["note"] = trf!(
            "画像・描く内容（art）・フキダシの入ったコマが{kept}個あります。{kept}コマ以上のテンプレートを選んでください。コマを減らすときは、先に中身を別のコマへ移すか消してください",
            "{kept} panels contain images, art descriptions, or balloons. Choose a template with at least {kept} panels. To use fewer, first move their contents to other panels or remove them"
        )
        .into();
    }
    about["layouts"] = chosen.iter().map(|(number, t)| entry(*number, t, sheet.as_ref(), kept)).collect();
    let picture = (!chosen.is_empty()).then(|| samples(&chosen, &project.book.page)).transpose()?;
    Ok((about, picture))
}

fn entry(number: usize, template: &Template, sheet: Option<&Sheet>, kept: usize) -> Value {
    let Template { name, count, good_for, .. } = template;
    let ids: Vec<_> = (1..=*count).map(|n| format!("p{n}")).collect();
    let rows = template.rows(&ids);
    let mut entry = json!({ "no": number, "name": name, "count": count, "good_for": good_for, "rows": rows });
    let Some(sheet) = sheet else { return entry };
    match sheet.use_template(template) {
        Some(edits) => {
            // 段も、そのページの実際のIDで見せる
            let rows = edits.iter().find_map(|e| match e {
                Edit::Set { target, values } if target == "layout" => values.get("rows"),
                _ => None,
            });
            entry["rows"] = json!(rows);
            entry["edits"] = json!(edits);
        }
        None => {
            entry["unusable"] = trf!(
                "中身のあるコマが{kept}個あり、{count}コマには入りません",
                "{kept} panels have contents and do not fit in {count}"
            )
            .into();
        }
    }
    entry
}
