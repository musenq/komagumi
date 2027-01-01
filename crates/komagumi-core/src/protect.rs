//! 仕上がったページの編集ロック。原稿に `locked = true` と書き、保存の入り口（`history.rs`）で編集を断る。
//!
//! 履歴には、この行を除いた原稿を残す。残すと、元に戻したときに、またロックがかかってしまう。

use std::borrow::Cow;

use toml_edit::{DocumentMut, Item, value};

use crate::edit::{ApplyError, parse_document, replace_file};
use crate::history::{self, Target};
use crate::{Error, Project, Result};

const KEY: &str = "locked";

/// ロックのかかった原稿なら、読んだもの。書式が壊れていれば、直せるように、かかっていないとみなす
fn locked(source: &str) -> Option<DocumentMut> {
    // ほとんどのページにはないので、読まずに済ませる
    let doc: DocumentMut = source.contains(KEY).then(|| source.parse().ok())??;
    (doc.get(KEY).and_then(Item::as_bool) == Some(true)).then_some(doc)
}

pub fn is_locked(source: &str) -> bool {
    locked(source).is_some()
}

/// 履歴に残す中身
pub(crate) fn without_lock(source: &str) -> Cow<'_, str> {
    match locked(source) {
        Some(mut doc) => {
            doc.remove(KEY);
            doc.to_string().into()
        }
        None => source.into(),
    }
}

/// ロックがかかっていたら断る
pub(crate) fn unlocked(page: u32, source: &str) -> Result<()> {
    if is_locked(source) { Err(Error::Locked(page)) } else { Ok(()) }
}

/// ページをロックするか、外す。変わったら `true`
pub fn set_locked(project: &Project, page: u32, on: bool) -> std::result::Result<bool, ApplyError> {
    let source = project.page_source(page)?;
    if is_locked(&source) == on {
        return Ok(false);
    }
    let edited = if on {
        // 読めないページをロックすると、直せなくなる
        project.parse_page(page, &source)?;
        let mut doc = parse_document(&source)?;
        doc[KEY] = value(true);
        doc.to_string()
    } else {
        without_lock(&source).into_owned()
    };
    // 直接書き換えた分があれば、履歴に入れておく
    history::remember(&project.root, Target::Page(page));
    replace_file(&project.page_path(page), &source, &edited)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{Request, apply_request, replace_page, version};
    use crate::history::{Step, travel};
    use crate::manuscript::BOOK_FILE;
    use crate::pages::{move_page, remove_pages};

    struct Work(Project);

    impl Work {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("komagumi-protect-{name}-{}", std::process::id()));
            std::fs::create_dir_all(root.join("pages")).unwrap();
            std::fs::write(root.join(BOOK_FILE), "schema = 1\n").unwrap();
            for n in 1..=3 {
                std::fs::write(Target::Page(n).path(&root), page("初め")).unwrap();
            }
            Self(Project::open(root).unwrap())
        }

        fn source(&self, n: u32) -> String {
            self.0.page_source(n).unwrap()
        }

        fn write(&self, n: u32, text: &str) -> std::result::Result<String, ApplyError> {
            let edits = serde_json::from_value(serde_json::json!([{"op": "set", "target": "b1", "text": text}]));
            let request = Request { version: version(&self.source(n)), edits: edits.unwrap() };
            apply_request(&self.0, n, &request, true)?;
            apply_request(&self.0, n, &request, false)
        }

        fn undo(&self, n: u32) -> std::result::Result<String, ApplyError> {
            travel(&self.0.root, Target::Page(n), None, Step::Undo).map(|m| m.source)
        }
    }

    impl Drop for Work {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0.root);
        }
    }

    fn page(text: &str) -> String {
        format!(
            "# 扉\nschema = 1 # 版\n\n# コマ割り\n[layout]\nrows = [{{ height = 1, panels = [\"p1\"] }}]\n\n[[panel]]\n\
             id = \"p1\"\n\n[[balloon]]\nid = \"b1\"\npanel = \"p1\"\nat = [0.5, 0.5]\ntext = \"{text}\"\n"
        )
    }

    fn refused<T: std::fmt::Debug>(result: std::result::Result<T, ApplyError>) {
        assert!(matches!(result, Err(ApplyError::Failed(Error::Locked(2)))), "{result:?}");
    }

    #[test]
    fn a_locked_page_is_not_changed_by_any_edit() {
        let work = Work::new("refuse");
        work.write(2, "二").unwrap();
        let before = work.source(2);
        assert!(set_locked(&work.0, 2, true).unwrap());
        assert!(!set_locked(&work.0, 2, true).unwrap());
        let locked = work.source(2);
        assert!(locked.contains("\nlocked = true\n") && work.0.page(2).unwrap().locked, "{locked}");
        refused(work.write(2, "三"));
        refused(replace_page(&work.0, 2, &version(&locked), &page("三"), true));
        refused(work.undo(2));
        refused(remove_pages(&work.0, &[1, 2], None));
        assert_eq!(work.source(2), locked);
        // ほかのページは直せる
        work.write(1, "一").unwrap();
        // 外すと、かける前と1文字も違わない
        assert!(set_locked(&work.0, 2, false).unwrap());
        assert_eq!(work.source(2), before);
        work.write(2, "三").unwrap();
    }

    #[test]
    fn locking_does_not_get_in_the_way_of_undoing() {
        let work = Work::new("undo");
        work.write(2, "二").unwrap();
        set_locked(&work.0, 2, true).unwrap();
        // 書き出すときの記録にも、残らない
        history::remember(&work.0.root, Target::Page(2));
        set_locked(&work.0, 2, false).unwrap();
        work.write(2, "三").unwrap();
        assert!(work.undo(2).unwrap().contains("二"));
        assert!(work.undo(2).unwrap().contains("初め"));
        assert!(work.undo(2).is_err());
    }

    #[test]
    fn a_locked_page_keeps_its_lock_when_its_number_changes() {
        let work = Work::new("move");
        set_locked(&work.0, 1, true).unwrap();
        move_page(&work.0, 3, 1, None).unwrap();
        assert_eq!([1, 2, 3].map(|n| is_locked(&work.source(n))), [false, true, false]);
        // 足したページをロックしたあとで、足すのを取り消しても、消えない
        let added = work.0.create_page(None, &page("新")).unwrap();
        set_locked(&work.0, added, true).unwrap();
        assert!(travel(&work.0.root, Target::Pages, None, Step::Undo).is_err());
        assert!(is_locked(&work.source(added)));
    }

    #[test]
    fn a_broken_page_cannot_be_locked() {
        let work = Work::new("broken");
        std::fs::write(Target::Page(2).path(&work.0.root), page("二").replace("\"p1\"] }", "\"p9\"] }")).unwrap();
        assert!(set_locked(&work.0, 2, true).is_err());
        assert!(!is_locked("locked = true\nschema = "));
        assert!(!is_locked(&page("locked = true")));
    }
}
