//! ページの並びの変更。ファイル名の番号を付け替え、編集の履歴も一緒に移す。
//!
//! 消したページは `.komagumi/removed/` に移すだけなので、元に戻せる。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::edit::{error, rename, stale_unless};
use crate::history::{FOLDER, History, Moved, Step, Target, now};
use crate::manuscript::read;
use crate::protect::unlocked;
use crate::{Error, Project, Result, edit::ApplyError};

/// 並びを1回変えた内容。逆にたどれば元に戻る
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct Shift {
    /// しまう場所の名前
    key: String,
    /// しまうページ
    #[serde(default)]
    taken: Vec<u32>,
    /// しまった所から戻すページ
    #[serde(default)]
    put: Vec<u32>,
    /// 番号が変わるページ [前, 後]
    #[serde(default)]
    moved: Vec<[u32; 2]>,
}

/// 並べ替えた結果
#[derive(Debug)]
pub struct Rearranged {
    /// 今あるページ
    pub pages: Vec<u32>,
    /// 番号が変わったページ [前, 後]
    pub renumbered: Vec<[u32; 2]>,
    /// 並びの版。元に戻すときに使う
    pub version: String,
}

/// `from` ページを `to` ページの位置へ動かし、間のページをずらす。`given` は読んだ時点の `from` の版
pub fn move_page(
    project: &Project,
    from: u32,
    to: u32,
    given: Option<&str>,
) -> std::result::Result<Rearranged, ApplyError> {
    let numbers = project.page_numbers()?;
    let place = |n| numbers.iter().position(|m| *m == n).ok_or_else(|| project.no_page(n));
    let (a, b) = (place(from)?, place(to)?);
    if a == b {
        return Err(
            error(trf!("{from}ページは既にその位置にあります", "Page {from} is already at that position")).into()
        );
    }
    if let Some(given) = given {
        stale_unless(given, &project.page_source(from)?)?;
    }
    let mut order = numbers.clone();
    let moving = order.remove(a);
    order.insert(b, moving);
    let moved = order.iter().zip(&numbers).filter(|(old, new)| old != new).map(|(old, new)| [*old, *new]).collect();
    commit(
        project,
        Shift { moved, ..Shift::default() },
        &trf!("{from}ページを{to}ページの位置へ移動", "Move page {from} to position {to}"),
    )
}

/// ページを消し、続きの番号を詰める。`given` は1ページだけ消すときの、読んだ時点の版
pub fn remove_pages(
    project: &Project,
    pages: &[u32],
    given: Option<&str>,
) -> std::result::Result<Rearranged, ApplyError> {
    let numbers = project.page_numbers()?;
    let mut taken = pages.to_vec();
    taken.sort_unstable();
    taken.dedup();
    if let Some(missing) = taken.iter().find(|n| !numbers.contains(n)) {
        return Err(project.no_page(*missing).into());
    }
    if let (Some(given), [page]) = (given, &taken[..]) {
        stale_unless(given, &project.page_source(*page)?)?;
    }
    let mut moved = Vec::new();
    let (mut last, mut gap) = (0, 0);
    for n in numbers {
        // もともと番号が飛んでいる所から先は、詰めない
        if n != last + 1 {
            gap = 0;
        }
        last = n;
        if taken.contains(&n) {
            gap += 1;
        } else if gap > 0 {
            moved.push([n, n - gap]);
        }
    }
    let names: Vec<_> = taken.iter().map(u32::to_string).collect();
    let note = trf!("{}ページを削除", "Delete pages: {}", names.join(tr!("、", ", ")));
    commit(project, Shift { taken, moved, ..Shift::default() }, &note)
}

/// `after` ページの次に新しいページを入れ、続きの番号をずらす。1回で元に戻せる
pub fn insert_page(project: &Project, after: u32, source: &str) -> std::result::Result<Rearranged, ApplyError> {
    let numbers = project.page_numbers()?;
    if !numbers.contains(&after) {
        return Err(project.no_page(after).into());
    }
    let page = after + 1;
    project.parse_page(page, source)?;
    // 番号が飛んでいる所があれば、そこから先はずらさない
    let moved = (page..).take_while(|n| numbers.contains(n)).map(|n| [n, n + 1]).collect();
    let shift = Shift { key: key(), put: vec![page], moved, ..Shift::default() };
    // しまってあったページを取り出すのと、同じ手順で入れる
    let path = stored(&project.root, &shift.key, page).join("page.toml");
    let io = |cause| Error::Io { path: path.display().to_string(), cause };
    std::fs::create_dir_all(path.with_file_name("")).map_err(io)?;
    std::fs::write(&path, source).map_err(io)?;
    commit(project, shift, &trf!("{after}ページの次にページを追加", "Insert page after page {after}"))
}

/// ページを足したことを履歴に入れ、元に戻せるようにする
pub(crate) fn added(root: &Path, page: u32) {
    let mut history = History::open(root, Target::Pages);
    // 足すのを逆にたどると、しまうことになる
    let shift = Shift { key: key(), put: vec![page], ..Shift::default() };
    let _ =
        begin(&mut history).and_then(|()| history.push_shift(&trf!("{page}ページを追加", "Add page {page}"), shift));
}

fn key() -> String {
    now().to_string()
}

/// 消したページをしまう場所
fn stored(root: &Path, key: &str, page: u32) -> PathBuf {
    root.join(FOLDER).join("removed").join(format!("{key}-{page:03}"))
}

/// 最初の変更の前に、戻る先を作る
fn begin(history: &mut History) -> Result<()> {
    if history.is_empty() {
        history.push_shift(tr!("最初の記録", "First record"), Shift::default())
    } else {
        Ok(())
    }
}

fn commit(project: &Project, mut shift: Shift, note: &str) -> std::result::Result<Rearranged, ApplyError> {
    let root = &project.root;
    if shift.key.is_empty() {
        shift.key = key();
    }
    let mut history = History::open(root, Target::Pages);
    begin(&mut history)?;
    run(root, &shift)?;
    let renumbered = shift.moved.clone();
    if let Err(e) = history.push_shift(note, shift.clone()) {
        // 記録できないと戻せなくなるので、なかったことにする
        run(root, &shift.inverse())?;
        return Err(e.into());
    }
    Ok(Rearranged { pages: project.page_numbers()?, renumbered, version: history.version().unwrap_or_default() })
}

impl Shift {
    fn inverse(&self) -> Self {
        Self {
            key: self.key.clone(),
            taken: self.put.clone(),
            put: self.taken.clone(),
            moved: self.moved.iter().map(|[a, b]| [*b, *a]).collect(),
        }
    }
}

/// ファイルを動かす。途中で失敗したら、動かしたものを戻す
fn run(root: &Path, shift: &Shift) -> Result<()> {
    let page = |n| Target::Page(n).path(root);
    let log = |n| Target::Page(n).folder(root);
    let stored = |key: &str, n: u32| stored(root, key, n);
    // 番号を入れ替えるため、いったん別の名前にする。ページとして読まれない名前にしておく
    let aside = |path: PathBuf| {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        path.with_file_name(format!(".{name}.moving"))
    };

    let leaving: Vec<u32> = shift.taken.iter().copied().chain(shift.moved.iter().map(|m| m[0])).collect();
    let arriving: Vec<u32> = shift.put.iter().copied().chain(shift.moved.iter().map(|m| m[1])).collect();
    let changed = || {
        error(tr!(
            "ページファイルが外部で直接追加・削除またはリネームされています。元の並びに戻してからやり直してください",
            "Page files were added, deleted, or renamed outside komagumi. Restore the original order and try again"
        ))
    };
    if leaving.iter().any(|n| !page(*n).exists())
        || arriving.iter().any(|n| page(*n).exists() && !leaving.contains(n))
        || shift.put.iter().any(|n| !stored(&shift.key, *n).join("page.toml").exists())
    {
        return Err(changed());
    }
    for n in &shift.taken {
        unlocked(*n, &read(&page(*n))?)?;
    }

    let mut folders = vec![root.join(FOLDER).join("history")];
    let mut steps = Vec::new();
    for n in &leaving {
        // 何かあっても中身を取り出せるよう、動かす前に履歴へ入れる
        History::open(root, Target::Page(*n)).catch_up(&read(&page(*n))?)?;
        steps.push((page(*n), aside(page(*n))));
        steps.push((log(*n), aside(log(*n))));
    }
    for n in arriving.iter().filter(|n| !leaving.contains(n) && log(**n).exists()) {
        // ファイルを直接消したページの履歴が残っていたら、混ざらないようによける
        let old = stored(&format!("{}-old", key()), *n);
        steps.push((log(*n), old.join("history")));
        folders.push(old);
    }
    for n in &shift.taken {
        let to = stored(&shift.key, *n);
        steps.push((aside(page(*n)), to.join("page.toml")));
        steps.push((aside(log(*n)), to.join("history")));
        folders.push(to);
    }
    for [from, to] in &shift.moved {
        steps.push((aside(page(*from)), page(*to)));
        steps.push((aside(log(*from)), log(*to)));
    }
    for n in &shift.put {
        let from = stored(&shift.key, *n);
        steps.push((from.join("page.toml"), page(*n)));
        // 初めて入れるページには、まだ履歴がない
        if from.join("history").exists() {
            steps.push((from.join("history"), log(*n)));
        }
    }

    for folder in &folders {
        std::fs::create_dir_all(folder).map_err(|cause| Error::Io { path: folder.display().to_string(), cause })?;
    }
    for (i, (from, to)) in steps.iter().enumerate() {
        if let Err(cause) = rename(from, to) {
            for (from, to) in steps[..i].iter().rev() {
                let _ = rename(to, from);
            }
            return Err(Error::Io { path: from.display().to_string(), cause });
        }
    }
    Ok(())
}

/// 並びの変更を元に戻すか、やり直す
pub(crate) fn travel(root: &Path, given: Option<&str>, step: Step) -> std::result::Result<Moved, ApplyError> {
    let mut history = History::open(root, Target::Pages);
    let from = history
        .version()
        .ok_or_else(|| error(tr!("ページ構成の変更履歴がありません", "No page order history found")))?;
    if given.is_some_and(|given| given != from) {
        return Err(error(trf!(
            "ページの並びが読み込み時から変更されています（現在の版は {from}）。get_history で確認してください",
            "The page order has changed since you last read it (current version: {from}). Check it with get_history"
        ))
        .into());
    }
    let goal = history.goal(step)?;
    let mut notes = Vec::new();
    let (up, down) = history.route(goal);
    for (state, next) in up {
        run(root, &state.shift().inverse())?;
        notes.push(state.note.clone());
        history.settle(next)?;
    }
    for state in down {
        run(root, &state.shift())?;
        notes.push(state.note.clone());
        history.settle(state.id)?;
    }
    let version = history.version().unwrap_or_default();
    Ok(Moved { target: Target::Pages, source: String::new(), version, from, notes })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::{last_edited, last_undone, list, save, travel};
    use crate::manuscript::BOOK_FILE;

    struct Work(Project);

    impl Work {
        /// 番号と同じセリフの入ったページを作る
        fn new(name: &str, pages: &[u32]) -> Self {
            let root = std::env::temp_dir().join(format!("komagumi-pages-{name}-{}", std::process::id()));
            std::fs::create_dir_all(root.join("pages")).unwrap();
            std::fs::write(root.join(BOOK_FILE), "schema = 1\n").unwrap();
            for n in pages {
                std::fs::write(Target::Page(*n).path(&root), page(&n.to_string())).unwrap();
            }
            Self(Project::open(root).unwrap())
        }

        /// `番号:セリフ` を並べたもの
        fn order(&self) -> String {
            let text = |n| {
                let source = self.0.page_source(n).unwrap();
                source.split("text = \"").nth(1).unwrap().split('"').next().unwrap().to_string()
            };
            let all: Vec<_> = self.0.page_numbers().unwrap().into_iter().map(|n| format!("{n}:{}", text(n))).collect();
            all.join(" ")
        }

        fn edit(&self, n: u32, text: &str) {
            save(&self.0.root, Target::Page(n), &self.0.page_source(n).unwrap(), &page(text), text).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(3));
        }

        fn go(&self, target: Target, step: Step) -> Vec<String> {
            travel(&self.0.root, target, None, step).unwrap().notes
        }
    }

    impl Drop for Work {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0.root);
        }
    }

    fn page(text: &str) -> String {
        format!(
            "schema = 1\n[layout]\nrows = [{{ height = 1, panels = [\"p1\"] }}]\n[[panel]]\nid = \"p1\"\n\
             [[balloon]]\nid = \"b1\"\npanel = \"p1\"\nat = [0.5, 0.5]\ntext = \"{text}\"\n"
        )
    }

    /// Windowsでは、中のファイルを誰かが読んでいる間、フォルダの名前を変えられない
    #[test]
    fn moving_waits_while_the_history_is_being_read() {
        let w = Work::new("busy", &[1, 2, 3]);
        move_page(&w.0, 1, 2, None).unwrap();
        let folder = Target::Page(1).folder(&w.0.root);
        let file = std::fs::read_dir(&folder).unwrap().map(|e| e.unwrap().path()).find(|p| p.is_file()).unwrap();
        let reading = std::fs::File::open(file).unwrap();
        let reader = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(100));
            drop(reading);
        });
        move_page(&w.0, 1, 3, None).unwrap();
        reader.join().unwrap();
    }

    #[test]
    fn page_is_inserted_and_taken_back_in_one_step() {
        let work = Work::new("insert", &[1, 2, 3, 5]);
        work.edit(2, "二");
        let done = insert_page(&work.0, 1, &page("新")).unwrap();
        // 4が空いているので、5は動かない
        assert_eq!(work.order(), "1:1 2:新 3:二 4:3 5:5");
        assert_eq!(done.renumbered, [[2, 3], [3, 4]]);
        assert_eq!(work.go(Target::Page(3), Step::Undo), ["二"]);
        work.go(Target::Page(3), Step::Redo);
        work.edit(2, "新しい");
        assert_eq!(work.go(Target::Pages, Step::Undo), ["1ページの次にページを追加"]);
        assert_eq!(work.order(), "1:1 2:二 3:3 5:5");
        work.go(Target::Pages, Step::Redo);
        assert_eq!(work.order(), "1:1 2:新しい 3:二 4:3 5:5");
        assert_eq!(work.go(Target::Page(2), Step::Undo), ["新しい"]);
        assert!(insert_page(&work.0, 9, &page("新")).is_err());
        assert!(insert_page(&work.0, 1, "schema = ").is_err());
    }

    #[test]
    fn pages_move_with_their_history() {
        let work = Work::new("move", &[1, 2, 3, 4]);
        work.edit(4, "四");
        let done = move_page(&work.0, 4, 2, None).unwrap();
        assert_eq!(work.order(), "1:1 2:四 3:2 4:3");
        assert_eq!((done.pages, done.renumbered), (vec![1, 2, 3, 4], vec![[4, 2], [2, 3], [3, 4]]));
        // 動かしたページの編集は、新しい番号で戻せる
        assert_eq!(work.go(Target::Page(2), Step::Undo), ["四"]);
        assert_eq!(work.order(), "1:1 2:4 3:2 4:3");
        assert_eq!(work.go(Target::Pages, Step::Undo), ["4ページを2ページの位置へ移動"]);
        assert_eq!(work.order(), "1:1 2:2 3:3 4:4");
        work.go(Target::Page(4), Step::Redo);
        move_page(&work.0, 1, 3, None).unwrap();
        assert_eq!(work.order(), "1:2 2:3 3:1 4:四");
        assert!(move_page(&work.0, 1, 9, None).unwrap_err().to_string().contains("009.toml"));
        assert!(move_page(&work.0, 2, 2, None).is_err());
        assert!(matches!(move_page(&work.0, 1, 2, Some("x")), Err(ApplyError::Stale { .. })));
    }

    #[test]
    fn removed_pages_come_back() {
        let work = Work::new("remove", &[1, 2, 3, 4, 7]);
        work.edit(2, "二");
        remove_pages(&work.0, &[3, 2], None).unwrap();
        // 番号が飛んでいる所から先は動かさない
        assert_eq!(work.order(), "1:1 2:4 7:7");
        work.edit(2, "四");
        assert_eq!(work.go(Target::Pages, Step::Undo), ["2、3ページを削除"]);
        assert_eq!(work.order(), "1:1 2:二 3:3 4:四 7:7");
        // 消したページの履歴も戻る
        work.go(Target::Page(2), Step::Undo);
        assert_eq!(work.order(), "1:1 2:2 3:3 4:四 7:7");
        work.go(Target::Pages, Step::Redo);
        assert_eq!(work.order(), "1:1 2:四 7:7");
        assert!(remove_pages(&work.0, &[3], None).is_err());
    }

    #[test]
    fn everything_is_undone_in_order_and_redone() {
        let work = Work::new("mixed", &[1, 2]);
        work.edit(1, "a");
        let added = work.0.create_page(None, &page("新")).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(3));
        work.edit(added, "b");
        move_page(&work.0, 3, 1, None).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(3));
        work.edit(2, "c");
        let after = work.order();
        assert_eq!(after, "1:b 2:c 3:2");

        let mut undone = 0;
        while let Some(target) = last_edited(&work.0.root) {
            work.go(target, Step::Undo);
            std::thread::sleep(std::time::Duration::from_millis(3));
            undone += 1;
        }
        assert_eq!((work.order().as_str(), undone), ("1:1 2:2", 5));
        while let Some(target) = last_undone(&work.0.root) {
            work.go(target, Step::Redo);
            std::thread::sleep(std::time::Duration::from_millis(3));
            undone -= 1;
        }
        assert_eq!((work.order(), undone), (after, 0));
    }

    #[test]
    fn any_order_in_the_history_can_be_chosen() {
        let work = Work::new("choose", &[1, 2, 3]);
        let first = move_page(&work.0, 1, 3, None).unwrap().version;
        work.go(Target::Pages, Step::Undo);
        remove_pages(&work.0, &[1], None).unwrap();
        assert_eq!(work.order(), "1:2 2:3");
        // 消したのを戻してから、別に試した並びへ進む
        assert_eq!(work.go(Target::Pages, Step::To(&first)).len(), 2);
        assert_eq!(work.order(), "1:2 2:3 3:1");
        let entries = list(&work.0.root, Some(Target::Pages));
        assert_eq!(entries.iter().filter(|e| e.current).count(), 1);
        assert!(entries.iter().any(|e| e.current && e.version == first && e.target == "pages"), "{entries:?}");
    }

    #[test]
    fn files_changed_by_hand_are_not_overwritten() {
        let work = Work::new("hand", &[1, 2, 3]);
        remove_pages(&work.0, &[3], None).unwrap();
        // 人が同じ番号のページを作った
        std::fs::write(Target::Page(3).path(&work.0.root), page("手")).unwrap();
        assert!(travel(&work.0.root, Target::Pages, None, Step::Undo).unwrap_err().to_string().contains("直接"));
        assert_eq!(work.order(), "1:1 2:2 3:手");
        assert!(travel(&work.0.root, Target::Pages, Some("x"), Step::Undo).is_err());
    }
}
