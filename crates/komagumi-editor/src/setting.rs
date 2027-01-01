//! 作品全体の設定（`komagumi.toml`）の保存。書き換える項目だけを、今のファイルと比べてから変える。

use std::path::Path;

use komagumi_core::edit::{ApplyError, Request, version};
use komagumi_core::edit_book::{BookEdit, apply_book_request};
use komagumi_core::manuscript::{BOOK_FILE, Book, Language, parse_book};
use komagumi_core::{tr, trf};
use serde_json::{Map, Value};

pub fn changed() -> &'static str {
    tr!(
        "AIまたは他のアプリが同じ設定を先に変更しました。最新の値を表示していますので、確認してから再度変更してください",
        "An AI or another app modified this setting first. The latest value is now shown; review it and apply your change again"
    )
}

/// 読んだ設定と、ファイルに書いてあるとおりの値
pub struct Setting {
    pub book: Book,
    written: Value,
}

/// 変えること。`was` は、決めたときにファイルにあった値
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// `path` は `margin.top` のように、表の中の項目も指せる
    Set {
        target: String,
        path: &'static str,
        was: Value,
        value: Value,
    },
    AddStyle {
        name: String,
        values: Map<String, Value>,
    },
    /// 書体スタイルを消すか、英語版で決めた値をやめる
    Remove {
        target: String,
        was: Value,
    },
    /// 英語版を作り始める
    AddEdition,
}

/// `edition` があれば、その版のスタイル
pub fn style_target(name: &str, edition: Option<Language>) -> String {
    match edition {
        Some(language) => format!("{}.styles.{name}", language.code()),
        None => format!("styles.{name}"),
    }
}

/// `target` の表までの道。スタイルの名前には、`.` も使える
fn steps(target: &str) -> Vec<&str> {
    let style = |path: &str| target.strip_prefix(path).filter(|name| !name.is_empty());
    match (style("styles."), style("en.styles.")) {
        (Some(name), _) => vec!["styles", name],
        (_, Some(name)) => vec!["en", "styles", name],
        _ if target == "book" => vec![],
        _ => vec![target],
    }
}

impl Setting {
    pub fn read(root: &Path) -> Result<Self, String> {
        Self::load(root).map(|s| s.0)
    }

    fn load(root: &Path) -> Result<(Self, String), String> {
        let source = std::fs::read_to_string(root.join(BOOK_FILE)).map_err(|e| format!("{BOOK_FILE}: {e}"))?;
        let book = parse_book(&source, BOOK_FILE).map_err(|e| e.to_string())?;
        let written = toml::from_str(&source).map_err(|e| e.to_string())?;
        Ok((Self { book, written }, source))
    }

    /// 書いてある表。`target` は編集命令と同じ名前
    pub fn table(&self, target: &str) -> &Value {
        steps(target).into_iter().fold(&self.written, |v, key| &v[key])
    }

    /// 書いてある値。なければ `null`
    pub fn value(&self, target: &str, path: &str) -> Value {
        path.split('.').fold(self.table(target), |v, key| &v[key]).clone()
    }

    /// 1つの項目を変えたときの設定。まだ保存しない
    pub fn trial(&self, target: &str, path: &str, value: Value) -> Option<Book> {
        let (key, value) = self.with(target, path, value);
        let mut written = self.written.clone();
        if !(value.is_null() && self.table(target).is_null()) {
            let table = steps(target).into_iter().fold(&mut written, |v, key| &mut v[key]);
            if value.is_null() {
                table.as_object_mut()?.remove(&key);
            } else {
                table[key] = value;
            }
        }
        parse_book(&toml::to_string(&written).ok()?, BOOK_FILE).ok()
    }

    /// 1つの項目を変えるときに書く、表の一番上の項目とその値
    fn with(&self, target: &str, path: &str, value: Value) -> (String, Value) {
        let Some((key, inner)) = path.split_once('.') else { return (path.to_owned(), value) };
        // `page_number = true` のように、表でない書き方もある
        let mut table = self.table(target)[key].as_object().cloned().unwrap_or_default();
        if value.is_null() {
            table.remove(inner);
        } else {
            table.insert(inner.to_owned(), value);
        }
        let value = match (table.is_empty(), key) {
            (true, "page_number") => true.into(),
            (true, _) => Value::Null,
            (false, _) => table.into(),
        };
        (key.to_owned(), value)
    }
}

/// 保存して、新しい設定を返す。失敗したときはファイルを変えない
pub fn save(root: &Path, change: &Change) -> Result<Setting, String> {
    const TRIES: usize = 5;
    for _ in 0..TRIES {
        let (now, source) = Setting::load(root)?;
        let edit = match change {
            Change::Set { target, path, was, value } => {
                if now.value(target, path) != *was {
                    return Err(changed().into());
                }
                let values = [now.with(target, path, value.clone())].into_iter().collect();
                BookEdit::Set { target: target.clone(), values }
            }
            Change::AddStyle { name, values } => {
                if now.book.styles.contains_key(name) {
                    return Err(trf!(
                        "「{name}」は既に存在します。別の名前にしてください",
                        "\"{name}\" already exists. Choose another name"
                    ));
                }
                BookEdit::Set { target: style_target(name, None), values: values.clone() }
            }
            Change::Remove { target, was } => {
                if now.table(target) != was {
                    return Err(changed().into());
                }
                BookEdit::Remove { target: target.clone() }
            }
            Change::AddEdition => {
                // 題名は、英語で書いてもらうまで、日本語版と同じにしておく
                let values = [("title".to_owned(), now.value("en", "title"))].into_iter().collect();
                BookEdit::Set { target: "en".into(), values }
            }
        };
        match apply_book_request(root, &Request { version: version(&source), edits: vec![edit] }, false) {
            Ok(_) => return Setting::read(root),
            // 読んでから書くまでの間に変わった。もう一度読んで比べる
            Err(ApplyError::Stale { .. }) => {}
            Err(ApplyError::Failed(e)) => return Err(e.to_string()),
        }
    }
    Err(changed().into())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::testing::Work;

    #[test]
    fn only_the_chosen_value_changes() {
        let work = Work::new("setting");
        let source = "schema = 1 # 版\ntitle = \"題\"\n[page]\nmargin = { top = 20 } # 広め\npage_number = true\n\
                      [styles.sfx]\nfont = \"gothic\"\nsize = 40\n";
        work.write(BOOK_FILE, source);
        let file = || std::fs::read_to_string(work.0.join(BOOK_FILE)).unwrap();
        let set = |target: &str, path: &'static str, was: Value, value: Value| {
            save(&work.0, &Change::Set { target: target.into(), path, was, value })
        };
        let now = set("page", "margin.left", Value::Null, json!(8)).unwrap();
        assert_eq!((now.book.page.margin.top, now.book.page.margin.left), (20.0, 8.0));
        assert!(file().contains("# 版") && file().contains("# 広め"), "{}", file());
        // 短い書き方の番号も、細かく決めて、元に戻せる
        set("page", "page_number.start", Value::Null, json!(5)).unwrap();
        assert!(file().contains("page_number = { start = 5 }"), "{}", file());
        set("page", "page_number.start", json!(5), Value::Null).unwrap();
        assert!(file().contains("page_number = true"), "{}", file());
        // 空になった表は残さない
        set("styles.sfx", "kana.scale", Value::Null, json!(1.1)).unwrap();
        set("styles.sfx", "kana.scale", json!(1.1), Value::Null).unwrap();
        assert!(!file().contains("kana"), "{}", file());

        // AIが別の項目を変えていても、両方残る。同じ項目なら、上書きしない
        work.write(BOOK_FILE, &file().replace("size = 40", "size = 44"));
        set("styles.sfx", "outline", Value::Null, json!(0.8)).unwrap();
        assert!(file().contains("size = 44") && file().contains("outline = 0.8"));
        assert_eq!(set("styles.sfx", "size", json!(40), json!(30)).err().unwrap(), changed());
        // 読めなくなる値は断る
        let before = file();
        assert!(set("page", "margin.top", json!(20), json!(900)).is_err());
        assert_eq!(file(), before);
    }

    #[test]
    fn styles_are_added_and_removed() {
        let work = Work::new("setting-style");
        let add = |name: &str| {
            let values = json!({ "font": "gothic", "size": 30 }).as_object().unwrap().clone();
            save(&work.0, &Change::AddStyle { name: name.into(), values })
        };
        let now = add("大声").unwrap();
        assert_eq!(now.book.styles["大声"].size, 30.0);
        assert!(add("大声").err().unwrap().contains("既に存在します"));
        assert!(add("normal").is_err());
        let remove = |was: Value| save(&work.0, &Change::Remove { target: "styles.大声".into(), was });
        assert_eq!(remove(json!({})).err().unwrap(), changed());
        assert!(!remove(now.table("styles.大声").clone()).unwrap().book.styles.contains_key("大声"));
    }
}
