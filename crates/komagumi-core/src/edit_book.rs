//! `komagumi.toml` の編集命令。全ページに効くので、書き換える前に全ページを読めることを確かめる。

use std::collections::BTreeSet;
use std::path::Path;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};
use toml_edit::{DocumentMut, Item, Table, TableLike};

use crate::edit::{ApplyError, Request, describe_set, error, parse_document, set, stale_unless, summary};
use crate::font::{Fonts, is_builtin};
use crate::history::{self, Target as Place};
use crate::manuscript::{BOOK_FILE, Book, Language, Project, inside, parse_book, read};
use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "lowercase")]
#[schemars(description = tr!(
    "`komagumi.toml` の編集命令。`target` は `book`（作品名）、`page`、`styles.名前` か、英語版の `en`、`en.styles.名前`",
    "An edit command for `komagumi.toml`. `target` is `book` (the title), `page`, `styles.<name>`, or, for the English edition, `en` or `en.styles.<name>`"
))]
pub enum BookEdit {
    #[schemars(description = tr!(
        "項目を書き換える。`null` にすると消えて、標準の値に戻る。ない書体スタイルを指定すると、新しく作る",
        "Changes keys. `null` removes a key and returns it to the default. A style that does not exist is created"
    ))]
    Set {
        target: String,
        #[serde(flatten)]
        values: Map<String, Json>,
    },
    #[schemars(description = tr!(
        "書体スタイルを消す。使っているフキダシがあると失敗する。`en` なら、英語版の設定を消す（訳したセリフは残る）",
        "Removes a style. Fails if a balloon uses it. With `en`, removes the settings of the English edition (the translated text stays)"
    ))]
    Remove { target: String },
}

enum Target<'a> {
    Book,
    Page,
    Style(&'a str),
    /// 英語版の題名など
    Edition,
    /// 英語版のスタイル
    EditionStyle(&'a str),
}

fn target(name: &str) -> Result<Target<'_>> {
    if let Some(style) = name.strip_prefix("en.styles.").filter(|s| !s.is_empty()) {
        return Ok(Target::EditionStyle(style));
    }
    match name.strip_prefix("styles.") {
        Some(style) if !style.is_empty() => Ok(Target::Style(style)),
        _ if name == "en" => Ok(Target::Edition),
        _ if name == "book" => Ok(Target::Book),
        _ if name == "page" => Ok(Target::Page),
        _ => Err(error(trf!(
            "「{name}」は編集できません。target には book、page、styles.<名前>、英語版の en または en.styles.<名前> を指定してください",
            "\"{name}\" cannot be edited. Set target to book, page, styles.<name>, or, for the English edition, en or en.styles.<name>"
        ))),
    }
}

/// 編集した中身を返す。1つでも失敗したらエラーになり、途中の結果は残らない
pub fn apply_book(source: &str, edits: &[BookEdit]) -> Result<String> {
    let mut doc = parse_document(source)?;
    for (i, edit) in edits.iter().enumerate() {
        apply_one(&mut doc, edit).map_err(|e| error(trf!("{}番目の編集: {e}", "Edit {}: {e}", i + 1)))?;
    }
    Ok(doc.to_string())
}

fn apply_one(doc: &mut DocumentMut, edit: &BookEdit) -> Result<()> {
    let not_table = |name: &str| error(trf!("{name} が表ではありません", "{name} is not a table"));
    match edit {
        BookEdit::Set { target: name, values } => match target(name)? {
            Target::Book => {
                if let Some(key) =
                    values.keys().find(|k| !["title", "language", "authors", "cover"].contains(&k.as_str()))
                {
                    return Err(error(trf!(
                        "book で編集できるのは title、language、authors、cover のみです（{key} は指定できません）。判型などは page、スタイルは styles.<名前> を target に指定してください",
                        "With book, only title, language, authors, and cover can be edited, not {key}. For the page size and similar settings, set target to page; for styles, use styles.<name>"
                    )));
                }
                set(doc.as_table_mut(), values)
            }
            Target::Page => {
                let page = doc.entry("page").or_insert_with(new_table);
                set(page.as_table_like_mut().ok_or_else(|| not_table("page"))?, values)
            }
            Target::Style(style) => set_style(doc.as_table_mut(), style, values),
            Target::Edition => {
                if let Some(key) = values.keys().find(|k| !["title", "authors", "cover"].contains(&k.as_str())) {
                    return Err(error(trf!(
                        "en で編集できるのは title、authors、cover のみです（{key} は指定できません）。英語版のスタイルは en.styles.<名前> を target に指定してください。判型とコマ割りは日本語版と共通です",
                        "With en, only title, authors, and cover can be edited, not {key}. For styles of the English edition, set target to en.styles.<name>. The page size and layout are shared with the Japanese edition"
                    )));
                }
                let en = doc.entry("en").or_insert_with(new_table);
                set(en.as_table_like_mut().ok_or_else(|| not_table("en"))?, values)
            }
            Target::EditionStyle(style) => {
                let en = doc.entry("en").or_insert_with(new_table);
                set_style(en.as_table_like_mut().ok_or_else(|| not_table("en"))?, style, values)
            }
        },
        BookEdit::Remove { target: name } => {
            let (styles, style) = match target(name)? {
                Target::Style(style) => {
                    // 英語版の違いだけが残ると、読めなくなる
                    let en = doc.get_mut("en").and_then(|en| en.get_mut("styles"));
                    _ = en.and_then(Item::as_table_like_mut).and_then(|t| t.remove(style));
                    (doc.get_mut("styles"), style)
                }
                Target::EditionStyle(style) => (doc.get_mut("en").and_then(|en| en.get_mut("styles")), style),
                Target::Edition => {
                    return doc.remove("en").map(drop).ok_or_else(|| {
                        error(tr!("英語版の [en] がありません", "There is no [en] for the English edition"))
                    });
                }
                _ => {
                    return Err(error(trf!(
                        "{name} は削除できません。削除できるのは styles.<名前>、en、en.styles.<名前> です",
                        "{name} cannot be removed. Only styles.<name>, en, and en.styles.<name> can be removed"
                    )));
                }
            };
            let removed = styles.and_then(Item::as_table_like_mut).and_then(|t| t.remove(style));
            removed
                .map(drop)
                .ok_or_else(|| error(trf!("スタイル「{style}」がありません", "Style \"{style}\" does not exist")))
        }
    }
}

/// `styles` の中の、1つのスタイルを書き換える。なければ作る
fn set_style(parent: &mut dyn TableLike, style: &str, values: &Map<String, Json>) -> Result<()> {
    let not_table = || error(trf!("styles.{style} が表ではありません", "styles.{style} is not a table"));
    let styles = parent.entry("styles").or_insert_with(|| {
        // [styles] の見出しは書かず、[styles.名前] だけにする
        let mut t = Table::new();
        t.set_implicit(true);
        Item::Table(t)
    });
    let styles = styles.as_table_like_mut().ok_or_else(not_table)?;
    if !styles.contains_key(style) {
        styles.insert(style, new_table());
    }
    set(styles.get_mut(style).and_then(Item::as_table_like_mut).ok_or_else(not_table)?, values)
}

fn new_table() -> Item {
    let mut table = Table::new();
    table.decor_mut().set_prefix("\n");
    Item::Table(table)
}

/// 使っている書体の指定
fn fonts(book: &Book) -> BTreeSet<&str> {
    let own = book.styles.values().flat_map(|s| {
        let part = [&s.kanji, &s.kana, &s.emphasis].into_iter().flatten().filter_map(|f| f.font.as_deref());
        std::iter::once(s.font.as_str()).chain(part)
    });
    let en = book.en.iter().flat_map(|en| en.styles.values()).flat_map(|s| {
        let strong = s.emphasis.as_ref().and_then(|f| f.font.as_deref());
        s.font.as_deref().into_iter().chain(strong)
    });
    own.chain(en).collect()
}

/// `komagumi.toml` を編集して保存し、新しい中身を返す。失敗したときはファイルに触らない
pub fn apply_book_request(
    root: &Path,
    request: &Request<BookEdit>,
    dry_run: bool,
) -> std::result::Result<String, ApplyError> {
    let path = root.join(BOOK_FILE);
    let source = read(&path)?;
    stale_unless(&request.version, &source)?;
    let edited = apply_book(&source, &request.edits)?;
    check(root, &source, &edited, false)?;
    if !dry_run && edited != source {
        let note = request.edits.iter().map(|e| match e {
            BookEdit::Set { target, values } => describe_set(target, values),
            BookEdit::Remove { target } => trf!("{target} を削除", "Delete {target}"),
        });
        history::save(root, Place::Book, &source, &edited, &summary(note))?;
    }
    Ok(edited)
}

/// 書き換えても、作品全体が今までどおり読めることを確かめる。
/// `trusted` は、人が前に書いた中身へ戻すときに真にする。フォルダの外の書体も使える
pub(crate) fn check(root: &Path, source: &str, edited: &str, trusted: bool) -> Result<()> {
    let broken = |e: Error| {
        error(trf!("編集すると作品が読めなくなります: {e}", "After this edit, the project can no longer be read: {e}"))
    };
    let new = parse_book(edited, BOOK_FILE).map_err(broken)?;
    // 値の間違いで読めなくなっていたときも、編集で直せるようにする
    let old = parse_book(source, BOOK_FILE).ok();

    let known = old.as_ref().map(fonts).unwrap_or_default();
    for font in fonts(&new).difference(&known) {
        if !trusted && !is_builtin(font) && !inside(Path::new(font)) {
            return Err(error(trf!(
                "フォント「{font}」は作品フォルダの外にあります。フォルダ内にコピーするか、{BOOK_FILE} に直接記述してください",
                "Font \"{font}\" is outside the project folder. Copy it into the folder, or write it directly in {BOOK_FILE}"
            )));
        }
        Fonts::default().load(font, root).map_err(broken)?;
    }

    let project = |book| Project { root: root.into(), book };
    let (old, new) = (old.map(project), project(new));
    let numbers = new.page_numbers()?;
    let readable = |old: Option<&Project>, new: &Project, name: &str| {
        for &n in &numbers {
            let Err(e) = new.page(n) else { continue };
            // もともと読めないページは、この編集のせいではない
            if old.is_some_and(|p| p.page(n).is_ok()) {
                return Err(error(trf!(
                    "編集すると{name}{n}ページが読めなくなります: {e}",
                    "After this edit, page {n}{name} can no longer be read: {e}"
                )));
            }
        }
        Ok(())
    };
    readable(old.as_ref(), &new, "")?;
    if new.book.en.is_some() {
        let english = |p: &Project| p.edition(Language::En);
        readable(
            old.as_ref().and_then(|p| english(p).ok()).as_ref(),
            &english(&new)?,
            tr!("英語版の", " of the English edition"),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const BOOK: &str = r#"schema = 1
title = "前の題"   # 仮

[page]
size = [182, 257]        # B5

[page.margin]
top = 10

[styles.normal]
font = "antique"
size = 20   # 級
"#;

    fn run(source: &str, edits: Json) -> Result<String> {
        let out = apply_book(source, &serde_json::from_value::<Vec<BookEdit>>(edits).unwrap())?;
        parse_book(&out, "b").unwrap();
        Ok(out)
    }

    #[test]
    fn values_change_and_comments_stay() {
        let out = run(
            BOOK,
            json!([
                { "op": "set", "target": "book", "title": "新しい題", "authors": ["名前"], "cover": "assets/a.png" },
                { "op": "set", "target": "page", "size": [128, 182], "margin": { "top": 12, "bottom": 9 } },
                { "op": "set", "target": "styles.normal", "size": 18 },
                { "op": "set", "target": "styles.sfx", "font": "gothic", "size": 44, "outline": 0.8 }
            ]),
        )
        .unwrap();
        assert!(out.contains("title = \"新しい題\"   # 仮"), "{out}");
        assert!(out.contains("size = [128, 182]        # B5") && out.contains("size = 18   # 級"), "{out}");
        assert!(out.ends_with("\n[styles.sfx]\nfont = \"gothic\"\nsize = 44\noutline = 0.8\n"), "{out}");
        let book = parse_book(&out, "b").unwrap();
        assert_eq!((book.page.margin.top, book.page.margin.bottom), (12.0, 9.0));
        assert_eq!((book.authors, book.cover), (vec!["名前".into()], Some("assets/a.png".into())));
    }

    #[test]
    fn tables_are_created_when_missing() {
        let edits = json!([
            { "op": "set", "target": "page", "bleed": 5 },
            { "op": "set", "target": "styles.太字", "font": "gothic", "size": 20, "kana": { "scale": 1.1 } }
        ]);
        for source in ["schema = 1\n", "schema = 1\nstyles = {}\n"] {
            let book = parse_book(&run(source, edits.clone()).unwrap(), "b").unwrap();
            assert_eq!((book.page.bleed, book.styles["太字"].size), (5.0, 20.0));
        }
        assert!(!run("schema = 1\n", edits).unwrap().contains("[styles]"));
    }

    #[test]
    fn mistakes_say_what_to_do() {
        let fail = |v| run(BOOK, v).unwrap_err().to_string();
        assert!(fail(json!([{ "op": "set", "target": "normal", "size": 1 }])).contains("styles.<名前>"));
        assert!(
            fail(json!([{ "op": "set", "target": "book", "page": {} }]))
                .contains("title、language、authors、cover のみ")
        );
        assert!(fail(json!([{ "op": "remove", "target": "page" }])).contains("削除できません"));
        assert!(fail(json!([{ "op": "remove", "target": "styles.x" }])).contains("1番目"));
        assert!(!run(BOOK, json!([{ "op": "remove", "target": "styles.normal" }])).unwrap().contains("antique"));
    }
}
