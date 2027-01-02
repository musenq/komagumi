//! 原稿の編集命令。コメントと並びを残したまま書き換える。

use std::path::Path;
use std::time::Duration;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};
use sha2::{Digest, Sha256};
use toml_edit::{Array, ArrayOfTables, DocumentMut, InlineTable, Item, Table, TableLike, Value};

use crate::edition::{self, check_other, localized};
use crate::history::{self, Target};
use crate::manuscript::{Language, read};
use crate::protect::unlocked;
use crate::{Error, Project, Result};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "lowercase")]
#[schemars(description = tr!(
    "編集命令。`target` は要素のID（`p1/b1` の形でもよい）か `layout`",
    "Edit command. `target` is an item ID (`p1/b1` also works) or `layout`"
))]
pub enum Edit {
    #[schemars(description = tr!("項目を書き換える。`null` にすると消す", "Updates keys. Setting a key to `null` removes it"))]
    Set {
        target: String,
        #[serde(flatten)]
        values: Map<String, Json>,
    },
    #[schemars(description = tr!(
        "コマ（`panel`）かフキダシ（`balloon`）を1つ足す。場所を省くと最後に入る",
        "Adds a panel (`panel`) or balloon (`balloon`). Appends to the end if no position is specified"
    ))]
    Add {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        panel: Option<Map<String, Json>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        balloon: Option<Map<String, Json>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<String>,
    },
    #[schemars(description = tr!(
        "書く順を変える。フキダシは後のものほど上に描かれる",
        "Reorders an item in the manuscript. Later balloons are drawn on top"
    ))]
    Move {
        target: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<String>,
    },
    #[schemars(description = tr!("コマかフキダシを消す", "Removes a panel or balloon"))]
    Remove { target: String },
}

/// `komagumi apply` に渡すファイルの中身。`E` は編集命令の種類
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request<E = Edit> {
    /// 読んだ時点の版。`komagumi show` が返す
    pub version: String,
    pub edits: Vec<E>,
}

/// 原稿の版。中身が1文字でも違えば変わる
pub fn version(source: &str) -> String {
    let mut v = crate::font::hex(&Sha256::digest(source));
    v.truncate(12);
    v
}

/// `digits`桁に丸める。原稿とJSONに、f32の誤差を出さないため
pub fn round(v: f32, digits: i32) -> f64 {
    let k = 10f64.powi(digits);
    let v = (f64::from(v) * k).round() / k;
    // -0.0 を書かない
    if v == 0.0 { 0.0 } else { v }
}

pub(crate) fn error(message: impl Into<String>) -> Error {
    Error::Edit(message.into())
}

pub(crate) fn parse_document(source: &str) -> Result<DocumentMut> {
    source
        .parse()
        .map_err(|e| error(trf!("原稿の書式が正しくありません\n{e}", "The manuscript is not valid TOML\n{e}")))
}

/// 編集した原稿を返す。1つでも失敗したらエラーになり、途中の結果は残らない
pub fn apply(source: &str, edits: &[Edit]) -> Result<String> {
    apply_as(source, edits, None)
}

/// `edition` があれば、その版を見ながらの編集とみなし、もとの版を変えないように書く（`Book::edited`）
pub fn apply_as(source: &str, edits: &[Edit], edition: Option<Language>) -> Result<String> {
    let mut doc = parse_document(source)?;
    for (i, edit) in edits.iter().enumerate() {
        let done = match edition {
            Some(language) => localized(&doc, edit, language).and_then(|edit| apply_one(&mut doc, &edit)),
            None => apply_one(&mut doc, edit),
        };
        done.map_err(|e| error(trf!("{}番目の編集: {e}", "Edit {}: {e}", i + 1)))?;
    }
    Ok(doc.to_string())
}

/// 編集した原稿を、読めることを確かめてから返す
pub fn apply_to_page(project: &Project, number: u32, source: &str, edits: &[Edit]) -> Result<String> {
    let edited = apply_as(source, edits, project.book.edited())?;
    project.parse_page(number, &edited).map_err(|e| {
        error(trf!("編集すると原稿が読めなくなります: {e}", "This edit produces an invalid manuscript: {e}"))
    })?;
    check_other(project, number, source, &edited)?;
    Ok(edited)
}

#[derive(Debug, thiserror::Error)]
pub enum ApplyError {
    /// 読んだあとに原稿が変わっていた
    #[error("{}", trf!(
        "原稿が読み込み時から変更されています（指定された版は {}、現在の版は {}）。最新の内容を読み直してから編集してください",
        "The manuscript has changed since you last read it (given version: {}, current version: {}). Reload the latest version before editing",
        .given, version(.current)
    ))]
    Stale { given: String, current: String },
    #[error(transparent)]
    Failed(#[from] Error),
}

/// ページを編集して保存し、新しい原稿を返す。失敗したときはファイルに触らない
pub fn apply_request(
    project: &Project,
    number: u32,
    request: &Request,
    dry_run: bool,
) -> std::result::Result<String, ApplyError> {
    let source = project.page_source(number)?;
    stale_unless(&request.version, &source)?;
    unlocked(number, &source)?;
    let edited = apply_to_page(project, number, &source, &request.edits)?;
    if !dry_run && edited != source {
        let note = request.edits.iter().map(describe);
        history::save(&project.root, Target::Page(number), &source, &edited, &summary(note))?;
    }
    Ok(edited)
}

/// ページの全文を置き換えて保存する。組めない原稿や、版が違うときは断り、ファイルに触らない
pub fn replace_page(
    project: &Project,
    number: u32,
    given: &str,
    source: &str,
    dry_run: bool,
) -> std::result::Result<(), ApplyError> {
    let current = project.page_source(number)?;
    stale_unless(given, &current)?;
    unlocked(number, &current)?;
    project
        .parse_page(number, source)
        .map_err(|e| error(trf!("原稿にエラーがあります: {e}", "Invalid manuscript: {e}")))?;
    check_other(project, number, &current, source)?;
    if !dry_run && source != current {
        history::save(
            &project.root,
            Target::Page(number),
            &current,
            source,
            tr!("全文を書き換え", "Rewrite entire page"),
        )?;
    }
    Ok(())
}

/// 版が違ったら、今の内容を付けて拒否する
pub(crate) fn stale_unless(given: &str, current: &str) -> std::result::Result<(), ApplyError> {
    if version(current) == given {
        return Ok(());
    }
    Err(ApplyError::Stale { given: given.into(), current: current.into() })
}

/// 履歴に残す、編集の要約
pub(crate) fn summary(edits: impl Iterator<Item = String>) -> String {
    const SHOWN: usize = 4;
    let all: Vec<_> = edits.collect();
    let rest = all.len().saturating_sub(SHOWN);
    let shown = all[..all.len() - rest].join(tr!("、", ", "));
    if rest > 0 { trf!("{shown}、ほか{rest}件", "{shown}, and {rest} more") } else { shown }
}

pub(crate) fn describe_set(target: &str, values: &Map<String, Json>) -> String {
    let keys: Vec<_> = values.keys().map(String::as_str).collect();
    trf!("{target} の {} を変更", "Update {} on {target}", keys.join(tr!(" と ", ", ")))
}

fn describe(edit: &Edit) -> String {
    match edit {
        Edit::Set { target, values } => describe_set(target, values),
        Edit::Add { panel, balloon, .. } => {
            let id = panel.iter().chain(balloon).find_map(|m| m.get("id")?.as_str());
            trf!("{} を追加", "Add {}", id.unwrap_or_default())
        }
        Edit::Move { target, .. } => trf!("{target} の順番を変更", "Reorder {target}"),
        Edit::Remove { target } => trf!("{target} を削除", "Delete {target}"),
    }
}

/// ファイルやフォルダの名前を変える。Windowsでは、エディタやウイルス対策ソフトがちょうど読んでいると断られるので、
/// 読み終わるまで少し待ってやり直す
pub(crate) fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    const WAIT: Duration = Duration::from_millis(20);
    const TRIES: usize = 50;
    for _ in 1..TRIES {
        match std::fs::rename(from, to) {
            // アクセスの拒否、共有の違反、ロックの違反
            Err(e) if cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32 | 33)) => std::thread::sleep(WAIT),
            done => return done,
        }
    }
    std::fs::rename(from, to)
}

/// `source` を読んで作った `edited` に、ファイルを置き換える
pub(crate) fn replace_file(path: &Path, source: &str, edited: &str) -> std::result::Result<(), ApplyError> {
    let io = |cause| Error::Io { path: path.display().to_string(), cause };
    // 別のファイルに書いてから置き換え、途中で止まっても原稿が壊れないようにする
    let temporary = path.with_extension(format!("toml.{}.tmp", std::process::id()));
    let result = std::fs::write(&temporary, edited).map_err(io).map_err(ApplyError::from).and_then(|()| {
        // 編集を組み立てている間に、人が保存していないか確かめる
        stale_unless(&version(source), &read(path)?)?;
        rename(&temporary, path).map_err(io).map_err(ApplyError::from)
    });
    if result.is_err() {
        // 残っても害はないので、消せなくてもよい
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

const KINDS: [&str; 2] = ["panel", "balloon"];

fn apply_one(doc: &mut DocumentMut, edit: &Edit) -> Result<()> {
    match edit {
        Edit::Set { target, values } if target == "layout" => {
            let table = doc.entry("layout").or_insert(Item::Table(Table::new()));
            set(
                table
                    .as_table_like_mut()
                    .ok_or_else(|| error(tr!("layout が表ではありません", "layout is not a table")))?,
                values,
            )
        }
        Edit::Set { target, values } => {
            let (kind, i) = find(doc, target)?;
            let table = tables(doc, kind).and_then(|t| t.get_mut(i)).ok_or_else(|| unknown(target))?;
            set(table, values)?;
            if kind == "balloon" && ["panel", "at"].iter().all(|key| values.contains_key(*key)) {
                // 別のコマに移すと、前のコマを基準にした英語版の位置は合わなくなる
                let en = table.get_mut(edition::KEY).and_then(Item::as_table_like_mut);
                if let Some(en) = en.filter(|en| !en.contains_key("panel")) {
                    en.remove("at");
                }
            }
            if let Some(new) = values.get("id").and_then(Json::as_str) {
                edition::follow(doc, kind, target.rsplit('/').next().unwrap_or(target), Some(new));
            }
            Ok(())
        }
        Edit::Add { panel, balloon, before, after } => {
            let (kind, values) = match (panel, balloon) {
                (Some(p), None) => ("panel", p),
                (None, Some(b)) => ("balloon", b),
                _ => {
                    return Err(error(tr!(
                        "add には panel か balloon のどちらか1つを書いてください",
                        "add requires either panel or balloon (not both)"
                    )));
                }
            };
            let mut table = Table::new();
            table.decor_mut().set_prefix("\n");
            set(&mut table, values)?;
            insert(doc, kind, table, before.as_deref(), after.as_deref())
        }
        Edit::Move { target, before, after } => {
            if before.is_none() && after.is_none() {
                return Err(error(tr!(
                    "move には before か after を書いてください",
                    "move requires either before or after"
                )));
            }
            let (kind, i) = find(doc, target)?;
            let mut table = tables(doc, kind).map(|t| t.remove(i)).ok_or_else(|| unknown(target))?;
            // ファイルの中の位置は、並びから決め直す
            forget_position(&mut table);
            insert(doc, kind, table, before.as_deref(), after.as_deref())
        }
        Edit::Remove { target } => {
            let (kind, i) = find(doc, target)?;
            if let Some(t) = tables(doc, kind) {
                t.remove(i);
            }
            edition::follow(doc, kind, target.rsplit('/').next().unwrap_or(target), None);
            Ok(())
        }
    }
}

fn unknown(target: &str) -> Error {
    error(trf!(
        "「{target}」がありません。コマかフキダシのID、または layout を指定してください",
        "\"{target}\" not found. Specify a panel ID, balloon ID, or layout"
    ))
}

fn tables<'a>(doc: &'a mut DocumentMut, kind: &str) -> Option<&'a mut ArrayOfTables> {
    doc.get_mut(kind)?.as_array_of_tables_mut()
}

/// IDから、種類と何番目かを探す
pub(crate) fn find(doc: &DocumentMut, target: &str) -> Result<(&'static str, usize)> {
    let id = target.rsplit('/').next().unwrap_or(target);
    for kind in KINDS {
        let Some(item) = doc.get(kind) else { continue };
        let list = item.as_array_of_tables().ok_or_else(|| {
            error(trf!(
                "{kind} が [[{kind}]] の形で書かれていないので編集できません。先に書き直してください",
                "Cannot edit {kind} because it is not formatted as [[{kind}]]. Rewrite it using [[{kind}]] first"
            ))
        })?;
        if let Some(i) = list.iter().position(|t| t.get("id").and_then(Item::as_str) == Some(id)) {
            return Ok((kind, i));
        }
    }
    Err(unknown(target))
}

fn insert(
    doc: &mut DocumentMut,
    kind: &'static str,
    table: Table,
    before: Option<&str>,
    after: Option<&str>,
) -> Result<()> {
    let index = match (before, after) {
        (Some(_), Some(_)) => {
            return Err(error(tr!(
                "before と after はどちらか一方のみ指定してください",
                "Specify either before or after, not both"
            )));
        }
        (Some(id), None) | (None, Some(id)) => {
            let (found, i) = find(doc, id)?;
            if found != kind {
                return Err(error(trf!(
                    "「{id}」は要素の種類が異なるため、移動先の基準にできません",
                    "\"{id}\" is a different element type and cannot be used as a target position"
                )));
            }
            Some(i + usize::from(after.is_some()))
        }
        (None, None) => None,
    };
    let list =
        doc.entry(kind).or_insert(Item::ArrayOfTables(ArrayOfTables::new())).as_array_of_tables_mut().ok_or_else(
            || {
                error(trf!(
                    "{kind} が [[{kind}]] の形で書かれていないので編集できません",
                    "Cannot edit {kind} because it is not formatted as [[{kind}]]"
                ))
            },
        )?;
    list.insert(index.unwrap_or(list.len()), table);
    // 先頭に入れたときは次の要素の位置を借りる。それ以外は前の要素の後ろに書かれる
    if index == Some(0) {
        let next = list.get(1).and_then(Table::position);
        if let Some(first) = list.get_mut(0) {
            first.set_position(next);
        }
    }
    Ok(())
}

fn forget_position(table: &mut Table) {
    table.set_position(None);
    for (_, item) in table.iter_mut() {
        match item {
            Item::Table(t) => forget_position(t),
            Item::ArrayOfTables(a) => a.iter_mut().for_each(forget_position),
            _ => {}
        }
    }
}

pub(crate) fn set(table: &mut dyn TableLike, values: &Map<String, Json>) -> Result<()> {
    for (key, new) in values {
        if new.is_null() {
            table.remove(key);
            continue;
        }
        // 英語版の違いは、書いた項目だけを変える。ほかの項目まで消すと、訳したセリフがなくなる
        if let (edition::KEY, Json::Object(values)) = (key.as_str(), new) {
            let en = table.entry(key).or_insert_with(|| Item::Value(InlineTable::new().into()));
            let en = en.as_table_like_mut().ok_or_else(|| error(tr!("en が表ではありません", "en is not a table")))?;
            set(en, values)?;
            if en.is_empty() {
                table.remove(key);
            } else if let Some(en) = table.get_mut(key).and_then(Item::as_inline_table_mut) {
                // 足した項目の前に、余分な空白を残さない
                en.fmt();
            }
            continue;
        }
        match table.get_mut(key).and_then(Item::as_value_mut) {
            Some(old) => merge(old, new, 0).map_err(|e| error(format!("{key}: {e}")))?,
            None => {
                let value = to_toml(new, 0).map_err(|e| error(format!("{key}: {e}")))?;
                table.insert(key, Item::Value(value));
            }
        }
    }
    Ok(())
}

/// 値を書き換える。配列と表は、変わらない部分のコメントや改行を残す。`depth` は、表の並びの入れ子の深さ
fn merge(old: &mut Value, new: &Json, depth: usize) -> std::result::Result<(), String> {
    match (&mut *old, new) {
        (Value::Array(a), Json::Array(b)) if a.len() == b.len() => {
            return a.iter_mut().zip(b).try_for_each(|(a, b)| merge(a, b, depth + usize::from(listed(new))));
        }
        (Value::InlineTable(a), Json::Object(b)) => {
            // 閉じるかっこの前の空白は、最後の値に付いている。最後の項目が変わったら移す
            let last = |t: &InlineTable| t.iter().last().map(|(k, v)| (k.to_owned(), v.decor().suffix().cloned()));
            let before = last(a);
            a.retain(|k, _| b.get(k).is_some_and(|v| !v.is_null()));
            for (key, value) in b.iter().filter(|(_, v)| !v.is_null()) {
                match a.get_mut(key) {
                    Some(old) => merge(old, value, depth)?,
                    None => {
                        a.insert(key, to_toml(value, depth)?);
                    }
                }
            }
            if let (Some((was, Some(space))), Some((now, _))) = (before, last(a))
                && was != now
            {
                if let Some(value) = a.get_mut(&was) {
                    value.decor_mut().set_suffix("");
                }
                if let Some(value) = a.get_mut(&now) {
                    value.decor_mut().set_suffix(space);
                }
            }
            return Ok(());
        }
        _ => {}
    }
    let value = to_toml(new, depth)?;
    // 同じ値なら、書き方（桁や引用符）もそのまま残す
    if same(old, &value) {
        return Ok(());
    }
    let decor = old.decor().clone();
    *old = value;
    *old.decor_mut() = decor;
    Ok(())
}

fn same(a: &Value, b: &Value) -> bool {
    let number = |v: &Value| v.as_float().or(v.as_integer().map(|i| i as f64));
    match (number(a), number(b)) {
        (Some(a), Some(b)) => a == b,
        _ => match (a.as_str(), b.as_str()) {
            (Some(a), Some(b)) => a == b,
            _ => a.as_bool().is_some() && a.as_bool() == b.as_bool(),
        },
    }
}

/// 段のような、表の並びか
fn listed(v: &Json) -> bool {
    v.as_array().is_some_and(|a| !a.is_empty() && a.iter().all(Json::is_object))
}

fn to_toml(v: &Json, depth: usize) -> std::result::Result<Value, String> {
    Ok(match v {
        Json::Null => {
            return Err(
                tr!("null は項目自体を削除するときのみ指定できます", "null can only be used to remove a key").into()
            );
        }
        Json::Bool(b) => (*b).into(),
        Json::Number(n) => match (n.as_i64(), n.as_f64()) {
            (Some(i), _) => i.into(),
            (None, Some(f)) => f.into(),
            _ => return Err(trf!("数 {n} を書けません", "Cannot format number {n}")),
        },
        Json::String(s) => string(s),
        Json::Array(a) => {
            let inner = depth + usize::from(listed(v));
            let mut out = a.iter().map(|v| to_toml(v, inner)).collect::<std::result::Result<Array, _>>()?;
            // 表の並びは、1行に1つずつ書く
            if listed(v) {
                let indent = |depth| format!("\n{}", "  ".repeat(depth));
                out.iter_mut().for_each(|v| v.decor_mut().set_prefix(indent(inner)));
                out.set_trailing_comma(true);
                out.set_trailing(indent(depth));
            }
            Value::Array(out)
        }
        Json::Object(o) => {
            let mut out = InlineTable::new();
            for (key, value) in o.iter().filter(|(_, v)| !v.is_null()) {
                out.insert(key, to_toml(value, depth)?);
            }
            Value::InlineTable(out)
        }
    })
}

/// 複数行のセリフは、原稿の見本と同じ `"""` の形で書く
fn string(s: &str) -> Value {
    let simple = s.contains('\n') && !s.contains(['\\', '"', '\r']) && !s.chars().any(|c| c != '\n' && c.is_control());
    simple.then(|| format!("\"\"\"\n{s}\"\"\"").parse().ok()).flatten().unwrap_or_else(|| s.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const PAGE: &str = r#"schema = 1

[layout]
rows = [
  { height = 3, panels = ["p1"], slant = 8 },   # 上の段
  { height = 2, panels = ["p2", "p3"] },
]

# 導入
[[panel]]
id = "p1"

[[panel]]
id = "p2"
keepout = [{ label = "顔", rect = [0.30, 0.20, 0.10, 0.10] }]

[[panel]]
id = "p3"

# 最初のセリフ
[[balloon]]
id = "b1"
panel = "p1"
at = [0.50, 0.40]   # 右上
text = "はい"

# 次のセリフ
[[balloon]]
id = "b2"
panel = "p1"
at = [0.2, 0.4]
text = """
なに
それ"""
"#;

    fn edits(v: Json) -> Vec<Edit> {
        serde_json::from_value(v).unwrap()
    }

    fn run(v: Json) -> String {
        let out = apply(PAGE, &edits(v)).unwrap();
        let book = crate::manuscript::parse_book("schema = 1", "b").unwrap();
        crate::manuscript::parse_page(&out, "p", &book).unwrap();
        out
    }

    /// 変わった行だけを (前, 後) で返す
    fn changed(out: &str) -> Vec<(&str, &str)> {
        assert_eq!(PAGE.lines().count(), out.lines().count(), "{out}");
        PAGE.lines().zip(out.lines()).filter(|(a, b)| a != b).collect()
    }

    #[test]
    fn set_changes_only_the_value_and_keeps_comments() {
        let out = run(json!([{ "op": "set", "target": "p1/b1", "at": [0.5, 0.45] }]));
        assert_eq!(changed(&out), [("at = [0.50, 0.40]   # 右上", "at = [0.50, 0.45]   # 右上")]);
        assert_eq!(run(json!([{ "op": "set", "target": "b1", "at": [0.5, 0.4] }])), PAGE);
    }

    #[test]
    fn layout_rows_keep_their_layout() {
        let rows = json!([
            { "height": 4, "panels": ["p1"], "slant": 8 },
            { "height": 2, "panels": ["p2", "p3"], "widths": [1, 2] }
        ]);
        let out = run(json!([{ "op": "set", "target": "layout", "rows": rows }]));
        let c = changed(&out);
        assert_eq!(c[0].1, "  { height = 4, panels = [\"p1\"], slant = 8 },   # 上の段");
        assert!(c.len() == 2 && c[1].1.contains("widths = [1, 2]"), "{out}");
    }

    #[test]
    fn null_removes_and_new_keys_are_added() {
        let out = run(json!([
            { "op": "set", "target": "p2", "keepout": null, "zoom": 1.2 },
            { "op": "set", "target": "b1", "text": "え\nっ" }
        ]));
        assert!(!out.contains("keepout") && out.contains("zoom = 1.2"), "{out}");
        assert!(out.contains("text = \"\"\"\nえ\nっ\"\"\"\n"), "{out}");
    }

    fn order(out: &str) -> Vec<&str> {
        out.lines().filter_map(|l| l.strip_prefix("id = \"")).map(|l| l.trim_end_matches('"')).collect()
    }

    #[test]
    fn elements_can_be_added_moved_and_removed() {
        let new = json!({ "id": "b3", "panel": "p2", "at": [0.5, 0.5], "text": "新" });
        assert_eq!(order(&run(json!([{ "op": "add", "balloon": new }]))), ["p1", "p2", "p3", "b1", "b2", "b3"]);
        for place in [json!({ "before": "b2" }), json!({ "after": "b1" })] {
            let mut add = json!({ "op": "add", "balloon": new });
            add.as_object_mut().unwrap().extend(place.as_object().unwrap().clone());
            assert_eq!(order(&run(json!([add]))), ["p1", "p2", "p3", "b1", "b3", "b2"]);
        }
        let first = run(json!([{ "op": "add", "balloon": new, "before": "b1" }]));
        assert_eq!(order(&first), ["p1", "p2", "p3", "b3", "b1", "b2"]);

        let moved = run(json!([{ "op": "move", "target": "b2", "before": "b1" }]));
        assert_eq!(order(&moved), ["p1", "p2", "p3", "b2", "b1"]);
        // コメントは要素と一緒に動く
        assert!(moved.contains("# 次のセリフ\n[[balloon]]\nid = \"b2\""), "{moved}");
        let moved = run(json!([{ "op": "move", "target": "b1", "after": "b2" }]));
        assert_eq!(order(&moved), ["p1", "p2", "p3", "b2", "b1"]);

        assert_eq!(order(&run(json!([{ "op": "remove", "target": "b1" }]))), ["p1", "p2", "p3", "b2"]);
    }

    #[test]
    fn adding_the_first_balloon_creates_the_list() {
        let page = "schema = 1\n[layout]\nrows = [{ height = 1, panels = [\"p1\"] }]\n\n[[panel]]\nid = \"p1\"\n";
        let add = json!([{ "op": "add", "balloon": { "id": "b1", "panel": "p1", "at": [0.5, 0.5], "text": "あ" } }]);
        let out = apply(page, &edits(add)).unwrap();
        assert!(out.starts_with(page) && out.contains("\n[[balloon]]\nid = \"b1\"\n"), "{out}");
    }

    #[test]
    fn mistakes_name_the_edit() {
        let fail = |v| apply(PAGE, &edits(v)).unwrap_err().to_string();
        let e = fail(json!([
            { "op": "set", "target": "b1", "text": "x" },
            { "op": "set", "target": "b9", "text": "x" }
        ]));
        assert!(e.contains("2番目") && e.contains("b9"), "{e}");
        assert!(fail(json!([{ "op": "add" }])).contains("panel か balloon"));
        assert!(fail(json!([{ "op": "move", "target": "b1", "before": "p1" }])).contains("種類が異なる"));
        assert!(fail(json!([{ "op": "move", "target": "b1", "before": "b1" }])).contains("b1"));
    }

    #[test]
    fn version_follows_the_content() {
        assert_eq!(version(PAGE), version(PAGE));
        assert_ne!(version(PAGE), version(&PAGE.replace("はい", "いいえ")));
        assert_eq!(version(PAGE).len(), 12);
    }
}
