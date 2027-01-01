//! 原稿の履歴。編集を元に戻し、やり直せるようにする。
//!
//! 作品フォルダの `.komagumi/history/` に、ページごと（と `komagumi.toml`）に分けて残す。
//! 原稿の一部ではないので、消しても作品は変わらない。
//! `log.jsonl` は後ろに足すだけで、戻してから別の編集をしても、取り消した側の記録は消えない。

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::edit::{ApplyError, error, replace_file, stale_unless, version};
use crate::manuscript::{BOOK_FILE, read};
use crate::pages::{self, Shift};
use crate::protect::{unlocked, without_lock};
use crate::{Error, Project, Result, edit_book};

pub(crate) const FOLDER: &str = ".komagumi";
const LOG: &str = "log.jsonl";

/// 履歴を分けて残す単位
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Target {
    /// `komagumi.toml`
    Book,
    Page(u32),
    /// ページの並び。足す、消す、入れ替える
    Pages,
}

impl Target {
    pub fn path(self, root: &Path) -> PathBuf {
        match self {
            Self::Book => root.join(BOOK_FILE),
            Self::Page(n) => root.join("pages").join(format!("{n:03}.toml")),
            Self::Pages => root.join("pages"),
        }
    }

    pub(crate) fn folder(self, root: &Path) -> PathBuf {
        let name = match self {
            Self::Book => "book".into(),
            Self::Page(n) => format!("page-{n:03}"),
            Self::Pages => "pages".into(),
        };
        root.join(FOLDER).join("history").join(name)
    }

    /// 履歴のあるもの
    fn all(root: &Path) -> Vec<Self> {
        let Ok(entries) = std::fs::read_dir(root.join(FOLDER).join("history")) else { return vec![] };
        let mut found: Vec<_> = entries
            .filter_map(|e| match e.ok()?.file_name().to_str()? {
                "book" => Some(Self::Book),
                "pages" => Some(Self::Pages),
                name => name.strip_prefix("page-")?.parse().ok().map(Self::Page),
            })
            .collect();
        found.sort_unstable();
        found
    }

    /// 原稿と同じように指定するときの名前
    pub fn name(self) -> String {
        match self {
            Self::Book => "book".into(),
            Self::Page(n) => n.to_string(),
            Self::Pages => "pages".into(),
        }
    }
}

/// `6`、`book`、`pages` のどれか
impl std::str::FromStr for Target {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, String> {
        match s.parse() {
            Ok(n) => Ok(Self::Page(n)),
            Err(_) if s == "book" => Ok(Self::Book),
            Err(_) if s == "pages" => Ok(Self::Pages),
            Err(_) => Err(tr!(
                "ページ番号、book（komagumi.toml）、pages（ページ構成）のいずれかを指定してください",
                "Specify a page number, book (komagumi.toml), or pages (the page order)"
            )
            .into()),
        }
    }
}

impl std::fmt::Display for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Book => f.write_str(BOOK_FILE),
            Self::Page(n) => f.write_str(&trf!("{n}ページ", "page {n}")),
            Self::Pages => f.write_str(tr!("ページ構成", "the page order")),
        }
    }
}

/// ある時点の原稿
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct State {
    pub(crate) id: u32,
    /// 中身は `<version>.toml` にある
    version: String,
    /// 1つ前の状態
    parent: Option<u32>,
    /// 記録した時刻（1970年からのミリ秒）
    at: u64,
    /// 何をしてこうなったか
    pub(crate) note: String,
    /// ページの並びを、1つ前からどう変えたか
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shift: Option<Shift>,
}

impl State {
    pub(crate) fn shift(&self) -> Shift {
        self.shift.clone().unwrap_or_default()
    }
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Line {
    State(State),
    /// 戻すかやり直して、今の状態が `head` に移った
    Moved {
        head: u32,
        at: u64,
    },
}

pub(crate) struct History {
    folder: PathBuf,
    states: Vec<State>,
    /// 最後に記録したときの状態
    head: Option<u32>,
    /// 取り消した状態と、その時刻
    undone: BTreeMap<u32, u64>,
}

/// `.komagumi` を作る。Gitを使う人の記録には混ぜない
pub(crate) fn private_folder(folder: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let ignore = folder.join(".gitignore");
    if ignore.exists() { Ok(()) } else { std::fs::write(&ignore, "*\n") }
}

pub(crate) fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

impl History {
    pub(crate) fn open(root: &Path, target: Target) -> Self {
        let folder = target.folder(root);
        let mut history = Self { folder, states: vec![], head: None, undone: BTreeMap::new() };
        // 読めない行は飛ばす。途中まで書かれた行があっても、残りを使えるようにする
        let log = std::fs::read(history.folder.join(LOG)).unwrap_or_default();
        for line in log.split(|b| *b == b'\n').filter_map(|l| serde_json::from_slice(l).ok()) {
            match line {
                Line::State(s) => {
                    history.head = Some(s.id);
                    history.states.push(s);
                }
                Line::Moved { head, at } => {
                    let left = history.line();
                    history.head = Some(head);
                    let kept = history.line();
                    history.undone.retain(|id, _| !kept.contains(id));
                    history.undone.extend(left.into_iter().filter(|id| !kept.contains(id)).map(|id| (id, at)));
                }
            }
        }
        history
    }

    fn state(&self, id: Option<u32>) -> Option<&State> {
        self.states.iter().rfind(|s| Some(s.id) == id)
    }

    fn head(&self) -> Option<&State> {
        self.state(self.head)
    }

    /// 今の状態から、前へたどる
    fn before(&self) -> impl Iterator<Item = &State> {
        // 壊れた記録で終わらなくなるのを防ぐ
        std::iter::successors(self.head(), |s| self.state(s.parent)).skip(1).take(self.states.len())
    }

    /// 最初の記録から今の状態までにあるもの
    fn line(&self) -> Vec<u32> {
        self.head().into_iter().chain(self.before()).map(|s| s.id).collect()
    }

    /// 取り消した中で、次にやり直すもの
    fn next(&self) -> Option<&State> {
        self.head.and_then(|head| self.states.iter().rfind(|s| s.parent == Some(head)))
    }

    fn content(&self, state: &State) -> Result<String> {
        let source = read(&self.folder.join(format!("{}.toml", state.version)))?;
        if version(&source) != state.version {
            return Err(error(trf!(
                "版 {} の記録が壊れています",
                "The record of version {} is damaged",
                state.version
            )));
        }
        Ok(source)
    }

    fn io(&self, cause: std::io::Error) -> Error {
        Error::Io { path: self.folder.display().to_string(), cause }
    }

    /// 中身を残す。履歴に入れるのは `push`
    fn keep(&self, source: &str) -> Result<()> {
        let source = &*without_lock(source);
        self.prepare()?;
        let path = self.folder.join(format!("{}.toml", version(source)));
        if std::fs::read_to_string(&path).is_ok_and(|s| s == source) {
            return Ok(());
        }
        std::fs::write(&path, source).map_err(|e| self.io(e))
    }

    /// フォルダを作る
    fn prepare(&self) -> Result<()> {
        std::fs::create_dir_all(&self.folder).map_err(|e| self.io(e))?;
        self.folder.ancestors().nth(2).map_or(Ok(()), private_folder).map_err(|e| self.io(e))
    }

    fn append(&self, line: &Line) -> Result<()> {
        let mut text = serde_json::to_string(line).map_err(|e| error(e.to_string()))?;
        text.push('\n');
        let file = std::fs::OpenOptions::new().create(true).append(true).open(self.folder.join(LOG));
        file.and_then(|mut f| f.write_all(text.as_bytes())).map_err(|e| self.io(e))
    }

    fn push(&mut self, source: &str, note: &str) -> Result<()> {
        let source = &*without_lock(source);
        let version = version(source);
        if self.head().is_some_and(|s| s.version == version) {
            return Ok(());
        }
        self.keep(source)?;
        let id = self.next_id();
        let state = State { id, version, parent: self.head, at: now(), note: note.into(), shift: None };
        self.enter(state)
    }

    fn next_id(&self) -> u32 {
        self.states.iter().map(|s| s.id + 1).max().unwrap_or(0)
    }

    fn enter(&mut self, state: State) -> Result<()> {
        self.append(&Line::State(state.clone()))?;
        self.head = Some(state.id);
        self.states.push(state);
        Ok(())
    }

    /// ページの並びの変更を足す。中身のファイルはなく、版は記録ごとに決める
    pub(crate) fn push_shift(&mut self, note: &str, shift: Shift) -> Result<()> {
        self.prepare()?;
        let (id, at) = (self.next_id(), now());
        let version = version(&format!("{id} {at} {note}"));
        self.enter(State { id, version, parent: self.head, at, note: note.into(), shift: Some(shift) })
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.states.is_empty()
    }

    /// 今の状態の版
    pub(crate) fn version(&self) -> Option<String> {
        self.head().map(|s| s.version.clone())
    }

    /// 移る先
    pub(crate) fn goal(&self, step: Step) -> Result<u32> {
        let found = match step {
            Step::Undo => self
                .before()
                .next()
                .ok_or(tr!("これより前の履歴がありません", "there is no earlier history").to_string()),
            Step::Redo => self.next().ok_or(tr!("やり直す履歴がありません", "there is nothing to redo").to_string()),
            Step::To(wanted) => self
                .find(wanted)
                .ok_or(trf!("版 {wanted} の履歴が見つかりません", "version {wanted} was not found in the history")),
        };
        let found = found.map_err(|e| error(trf!("ページ構成の{e}", "Page order: {e}")))?;
        if self.head == Some(found.id) {
            return Err(error(tr!("ページ構成は既にその版です", "The page order is already at that version")));
        }
        Ok(found.id)
    }

    /// `goal` までの道。取り消す状態（と、そのあとの状態）、進む状態の順
    pub(crate) fn route(&self, goal: u32) -> (Vec<(State, u32)>, Vec<State>) {
        let here = self.line();
        let mut down = Vec::new();
        let mut at = self.state(Some(goal));
        while let Some(s) = at.filter(|s| !here.contains(&s.id) && down.len() < self.states.len()) {
            down.push(s.clone());
            at = self.state(s.parent);
        }
        down.reverse();
        let meet = at.map(|s| s.id);
        let up = here.iter().take_while(|id| Some(**id) != meet);
        let up = up.filter_map(|id| self.state(Some(*id)).and_then(|s| Some((s.clone(), s.parent?)))).collect();
        (up, down)
    }

    /// 今の状態を `id` にする
    pub(crate) fn settle(&mut self, id: u32) -> Result<()> {
        self.append(&Line::Moved { head: id, at: now() })?;
        self.head = Some(id);
        Ok(())
    }

    fn find(&self, wanted: &str) -> Option<&State> {
        self.states.iter().rfind(|s| wanted.len() >= 4 && s.version.starts_with(wanted))
    }

    /// 今の原稿が記録と違うなら、komagumiの外で直されたものとして足す
    pub(crate) fn catch_up(&mut self, source: &str) -> Result<()> {
        let note = if self.states.is_empty() {
            tr!("最初の記録", "First record")
        } else {
            tr!("直接の書き換え", "Direct edit")
        };
        self.push(source, note)
    }
}

/// `source` を読んで作った `edited` を保存し、履歴に残す
pub(crate) fn save(
    root: &Path,
    target: Target,
    source: &str,
    edited: &str,
    note: &str,
) -> std::result::Result<(), ApplyError> {
    if let Target::Page(n) = target {
        unlocked(n, source)?;
    }
    // 戻せなくなるよりは、編集を断る。先に両方の中身を残してから書き換える
    let mut history = History::open(root, target);
    history.catch_up(source)?;
    history.keep(edited)?;
    replace_file(&target.path(root), source, edited)?;
    // ここで失敗しても、次の記録で「直接の書き換え」として入る
    let _ = history.push(edited, note);
    Ok(())
}

/// 今の原稿を履歴に残す。直接書き換えたものも、書き出すたびに残しておくため。残せなくても、書き出しは続けてよい
pub fn remember(root: &Path, target: Target) {
    if let Ok(source) = read(&target.path(root)) {
        let _ = History::open(root, target).catch_up(&source);
    }
}

/// 新しく作ったページを履歴に入れる
pub(crate) fn created(root: &Path, page: u32, source: &str) {
    let _ = History::open(root, Target::Page(page)).push(source, tr!("ページを作成", "Create the page"));
    pages::added(root, page);
}

/// どこへ移るか
#[derive(Debug, Clone, Copy)]
pub enum Step<'a> {
    /// 1つ前へ戻す
    Undo,
    /// 取り消したものを1つやり直す
    Redo,
    /// 指定した版にする
    To(&'a str),
}

#[derive(Debug)]
pub struct Moved {
    pub target: Target,
    /// 移ったあとの原稿。ページの並びでは空
    pub source: String,
    /// 移ったあとの版
    pub version: String,
    /// 移る前の版。ここへ戻ることもできる
    pub from: String,
    /// 取り消したか、やり直した編集
    pub notes: Vec<String>,
}

/// 履歴をたどって原稿を書き換える。`given` は読んだ時点の版で、違っていたら断る
pub fn travel(root: &Path, target: Target, given: Option<&str>, step: Step) -> std::result::Result<Moved, ApplyError> {
    if target == Target::Pages {
        return pages::travel(root, given, step);
    }
    let path = target.path(root);
    if let (Target::Page(n), false) = (target, path.exists()) {
        return Err(Project::open(root)?.no_page(n).into());
    }
    let source = read(&path)?;
    if let Some(given) = given {
        stale_unless(given, &source)?;
    }
    if let Target::Page(n) = target {
        unlocked(n, &source)?;
    }
    let mut history = History::open(root, target);
    if history.states.is_empty() {
        return Err(error(trf!(
            "{target}の履歴はまだありません。komagumi で編集または書き出しを行うと記録されます",
            "There is no history for {target} yet. It is recorded when you edit or export with komagumi"
        ))
        .into());
    }
    history.catch_up(&source)?;

    // 作品の設定が読めないときは、履歴のせいにせず、その理由を返す
    let project = match target {
        Target::Page(_) => Some(Project::open(root)?),
        Target::Book | Target::Pages => None,
    };
    let readable = |s: &State| -> Result<String> {
        let content = history.content(s)?;
        match (target, &project) {
            (Target::Page(n), Some(project)) => project.parse_page(n, &content).map(drop)?,
            _ => edit_book::check(root, &source, &content, true)?,
        }
        Ok(content)
    };
    let current = version(&source);
    let (goal, content) = match step {
        Step::Undo => {
            // 書きかけで読めない状態は、戻っても役に立たないので飛ばす。全部だめなら、すぐ前の状態の理由を返す
            let mut reason = None;
            let found = history.before().find_map(|s| match readable(s) {
                Ok(content) => Some((s, content)),
                Err(e) => {
                    reason.get_or_insert(e);
                    None
                }
            });
            found.ok_or_else(|| match reason {
                Some(e) => error(trf!("{target}を元に戻せません: {e}", "Cannot undo {target}: {e}")),
                None => {
                    error(trf!("{target}にはこれより前の履歴がありません", "There is no earlier history for {target}"))
                }
            })?
        }
        Step::Redo => {
            let next = history.next().ok_or_else(|| {
                error(trf!("{target}にはやり直す履歴がありません", "There is nothing to redo for {target}"))
            })?;
            (next, readable(next)?)
        }
        Step::To(wanted) => {
            let found = history.find(wanted);
            let found = found.ok_or_else(|| {
                error(trf!(
                    "{target}に版 {wanted} の履歴が見つかりません。komagumi history（MCPでは get_history）で確認してください",
                    "Version {wanted} was not found in the history of {target}. Check it with komagumi history (get_history in MCP)"
                ))
            })?;
            if found.version == current {
                return Err(error(trf!(
                    "{target}は既にその版です",
                    "The current version of {target} is already that one"
                ))
                .into());
            }
            let content = readable(found).map_err(|e| {
                error(trf!("版 {} には移れません: {e}", "Cannot move to version {}: {e}", found.version))
            })?;
            (found, content)
        }
    };

    let line = |ids: &mut dyn Iterator<Item = &State>, end: u32| -> Vec<String> {
        ids.take_while(|s| s.id != end).map(|s| s.note.clone()).collect()
    };
    let notes = match step {
        Step::Undo => line(&mut history.head().into_iter().chain(history.before()), goal.id),
        Step::Redo => vec![goal.note.clone()],
        Step::To(_) => vec![],
    };
    let head = goal.id;
    replace_file(&path, &source, &content)?;
    // 失敗しても、次の記録で「直接の書き換え」として入る
    let _ = history.append(&Line::Moved { head, at: now() });
    let version = version(&content);
    Ok(Moved { target, source: content, version, from: current, notes })
}

/// 作品全体で、最後の編集があったところ。`undo` で対象を省いたときに使う
pub fn last_edited(root: &Path) -> Option<Target> {
    let edited = Target::all(root).into_iter().filter_map(|t| {
        let history = History::open(root, t);
        history.before().next()?;
        Some((history.head()?.at, t))
    });
    edited.max().map(|(_, t)| t)
}

/// 作品全体で、最後に戻したところ。`redo` で対象を省いたときに使う
pub fn last_undone(root: &Path) -> Option<Target> {
    let undone = Target::all(root).into_iter().filter_map(|t| {
        let history = History::open(root, t);
        Some((*history.undone.get(&history.next()?.id)?, t))
    });
    undone.max().map(|(_, t)| t)
}

/// 戻せる編集と、やり直せる編集の説明。ないときは `None`。記録は増やさない
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Neighbors {
    pub undo: Option<String>,
    pub redo: Option<String>,
}

pub fn neighbors(root: &Path, target: Target) -> Neighbors {
    let history = History::open(root, target);
    let Some(head) = history.head() else { return Neighbors::default() };
    let file = read(&target.path(root)).ok().map(|s| version(&s));
    if target != Target::Pages && file.is_some_and(|v| v != head.version) {
        // まだ記録していない書き換えも、戻せば記録される
        return Neighbors { undo: Some(tr!("直接の書き換え", "Direct edit").into()), redo: None };
    }
    Neighbors { undo: history.before().next().map(|_| head.note.clone()), redo: history.next().map(|s| s.note.clone()) }
}

/// 一覧の1行
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Entry {
    /// ページ番号、`book`、`pages`（ページの並び）のどれか
    pub target: String,
    pub version: String,
    pub note: String,
    /// `5分前` のような、今から見た時刻
    pub ago: String,
    /// 今の原稿がこの状態か
    pub current: bool,
    /// 取り消されているか
    pub undone: bool,
    #[serde(skip)]
    at: u64,
}

/// 履歴を新しい順に返す。対象を省くと作品全体。記録は増やさない
pub fn list(root: &Path, target: Option<Target>) -> Vec<Entry> {
    let now = now();
    let mut out = Vec::new();
    for t in target.map_or_else(|| Target::all(root), |t| vec![t]) {
        let history = History::open(root, t);
        let name = t.name();
        let file = read(&t.path(root)).ok().map(|s| version(&s));
        let kept = history.line();
        // 並びには、比べるファイルがない
        let recorded = t == Target::Pages || history.head().is_some_and(|s| Some(&s.version) == file.as_ref());
        if let (Some(version), false, false) = (&file, recorded, history.states.is_empty()) {
            let note = tr!(
                "直接の書き換え（次に編集するか書き出すと記録されます）",
                "Direct edit (recorded at the next edit or export)"
            )
            .into();
            let (target, version) = (name.clone(), version.clone());
            out.push(Entry { target, version, note, ago: ago(0), current: true, undone: false, at: now });
        }
        // 同じ時刻の記録も、新しい順に並ぶようにする
        out.extend(history.states.iter().rev().map(|s| Entry {
            target: name.clone(),
            version: s.version.clone(),
            note: s.note.clone(),
            ago: ago(now.saturating_sub(s.at)),
            current: recorded && history.head == Some(s.id),
            undone: !kept.contains(&s.id),
            at: s.at,
        }));
    }
    out.sort_by_key(|e| std::cmp::Reverse(e.at));
    out
}

fn ago(ms: u64) -> String {
    match ms / 60_000 {
        0 => tr!("たった今", "just now").into(),
        m @ 1..60 => trf!("{m}分前", "{m} min ago"),
        m @ 60..1440 => trf!("{}時間前", "{} h ago", m / 60),
        m => trf!("{}日前", "{} d ago", m / 1440),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Work(PathBuf);

    impl Work {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("komagumi-history-{name}-{}", std::process::id()));
            std::fs::create_dir_all(root.join("pages")).unwrap();
            std::fs::write(root.join(BOOK_FILE), "schema = 1\n[styles.normal]\nfont = \"antique\"\nsize = 20\n")
                .unwrap();
            let work = Self(root);
            for n in [1, 2] {
                work.write(n, &page("0"));
            }
            work
        }

        fn write(&self, n: u32, source: &str) {
            std::fs::write(Target::Page(n).path(&self.0), source).unwrap();
        }

        fn read(&self, n: u32) -> String {
            read(&Target::Page(n).path(&self.0)).unwrap()
        }

        fn edit(&self, n: u32, text: &str) {
            save(&self.0, Target::Page(n), &self.read(n), &page(text), text).unwrap();
        }

        fn go(&self, n: u32, step: Step) -> std::result::Result<Moved, ApplyError> {
            travel(&self.0, Target::Page(n), None, step)
        }
    }

    impl Drop for Work {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn page(text: &str) -> String {
        format!(
            "schema = 1\n[layout]\nrows = [{{ height = 1, panels = [\"p1\"] }}]\n[[panel]]\nid = \"p1\"\n\
             [[balloon]]\nid = \"b1\"\npanel = \"p1\"\nat = [0.5, 0.5]\ntext = \"{text}\"\n"
        )
    }

    #[test]
    fn edits_are_undone_and_redone_one_by_one() {
        let work = Work::new("steps");
        assert!(work.go(1, Step::Undo).unwrap_err().to_string().contains("まだありません"));
        for text in ["1", "2", "3"] {
            work.edit(1, text);
        }
        for (text, note) in [("2", "3"), ("1", "2"), ("0", "1")] {
            assert_eq!(work.go(1, Step::Undo).unwrap().notes, [note]);
            assert_eq!(work.read(1), page(text));
        }
        assert!(work.go(1, Step::Undo).is_err());
        assert_eq!(work.read(1), page("0"), "戻せないときは変えない");
        for text in ["1", "2", "3"] {
            work.go(1, Step::Redo).unwrap();
            assert_eq!(work.read(1), page(text));
        }
        assert!(work.go(1, Step::Redo).is_err());
    }

    #[test]
    fn neighbors_tell_what_undo_and_redo_will_do() {
        let work = Work::new("neighbors");
        let look = || {
            let n = neighbors(&work.0, Target::Page(1));
            (n.undo.unwrap_or_default(), n.redo.unwrap_or_default())
        };
        let expect = |undo: &str, redo: &str| assert_eq!(look(), (undo.to_owned(), redo.to_owned()));
        expect("", "");
        work.edit(1, "1");
        work.edit(1, "2");
        expect("2", "");
        work.go(1, Step::Undo).unwrap();
        expect("1", "2");
        work.go(1, Step::Undo).unwrap();
        expect("", "1");
        // まだ記録していない書き換えも戻せる。見ただけでは記録しない
        work.write(1, &page("手"));
        expect("直接の書き換え", "");
        expect("直接の書き換え", "");
        assert_eq!(list(&work.0, Some(Target::Page(1))).len(), 4);
    }

    #[test]
    fn an_abandoned_edit_can_still_be_brought_back() {
        let work = Work::new("branch");
        work.edit(1, "1");
        work.go(1, Step::Undo).unwrap();
        work.edit(1, "2");
        assert!(work.go(1, Step::Redo).is_err());
        let list = list(&work.0, Some(Target::Page(1)));
        let marks: Vec<_> = list.iter().map(|e| (e.note.as_str(), e.current, e.undone)).collect();
        assert_eq!(marks, [("2", true, false), ("1", false, true), ("最初の記録", false, false)]);
        work.go(1, Step::To(&list[1].version[..6])).unwrap();
        assert_eq!(work.read(1), page("1"));
        // 「2」へも戻れる
        work.go(1, Step::To(&list[0].version)).unwrap();
        assert_eq!(work.read(1), page("2"));
        assert!(work.go(1, Step::To(&list[0].version)).unwrap_err().to_string().contains("既にその版"));
        assert!(work.go(1, Step::To("ffffff")).is_err());
    }

    #[test]
    fn changes_made_by_hand_are_a_step_too() {
        let work = Work::new("hand");
        work.edit(1, "1");
        work.write(1, &page("手"));
        let entries = list(&work.0, Some(Target::Page(1)));
        assert!(entries[0].current && entries[0].version == version(&page("手")), "{entries:?}");
        assert_eq!(entries.len(), 3);

        // 手で直した分だけが戻り、やり直せる
        assert_eq!(work.go(1, Step::Undo).unwrap().notes, ["直接の書き換え"]);
        assert_eq!(work.read(1), page("1"));
        work.go(1, Step::Redo).unwrap();
        assert_eq!(work.read(1), page("手"));

        // 書きかけの状態は飛ばして戻る
        work.write(1, "schema = 1\nこわれた");
        remember(&work.0, Target::Page(1));
        work.write(1, "schema = 1\nもっとこわれた");
        assert_eq!(work.go(1, Step::Undo).unwrap().notes.len(), 2);
        assert_eq!(work.read(1), page("手"));
    }

    #[test]
    fn a_stale_version_is_refused() {
        let work = Work::new("stale");
        work.edit(1, "1");
        let old = version(&work.read(1));
        work.write(1, &page("手"));
        let refused = travel(&work.0, Target::Page(1), Some(&old), Step::Undo);
        assert!(matches!(refused, Err(ApplyError::Stale { .. })));
        assert_eq!(work.read(1), page("手"));
    }

    #[test]
    fn the_last_edit_in_the_whole_work_is_found() {
        let work = Work::new("last");
        assert_eq!(last_edited(&work.0), None);
        let wait = || std::thread::sleep(std::time::Duration::from_millis(3));
        for (n, text) in [(1, "a"), (2, "b"), (1, "c")] {
            work.edit(n, text);
            wait();
        }
        for n in [1, 2, 1] {
            assert_eq!(last_edited(&work.0), Some(Target::Page(n)));
            work.go(n, Step::Undo).unwrap();
            wait();
        }
        assert_eq!(last_edited(&work.0), None);
        for n in [1, 2, 1] {
            assert_eq!(last_undone(&work.0), Some(Target::Page(n)));
            work.go(n, Step::Redo).unwrap();
            wait();
        }
        assert_eq!(last_undone(&work.0), None);
    }

    #[test]
    fn a_broken_log_does_not_stop_editing() {
        let work = Work::new("broken");
        work.edit(1, "1");
        let log = Target::Page(1).folder(&work.0).join(LOG);
        std::fs::OpenOptions::new().append(true).open(&log).unwrap().write_all(b"{\"id\":9,\"ver\n").unwrap();
        work.edit(1, "2");
        work.go(1, Step::Undo).unwrap();
        assert_eq!(work.read(1), page("1"));
        // 履歴を消しても、作品はそのまま使える
        std::fs::remove_dir_all(work.0.join(FOLDER)).unwrap();
        work.edit(1, "3");
        work.go(1, Step::Undo).unwrap();
        assert_eq!(work.read(1), page("1"));
    }

    #[test]
    fn the_book_can_be_undone_only_while_pages_stay_readable() {
        let work = Work::new("book");
        let book = |styles: &str| format!("schema = 1\n[styles.normal]\nfont = \"antique\"\nsize = 20\n{styles}");
        let sfx = "[styles.sfx]\nfont = \"gothic\"\nsize = 44\n";
        save(&work.0, Target::Book, &book(""), &book(sfx), "sfx を追加").unwrap();
        work.write(1, &page("ドン").replace("text", "style = \"sfx\"\ntext"));
        assert!(travel(&work.0, Target::Book, None, Step::Undo).is_err(), "使っている書体が消える");
        work.write(1, &page("0"));
        travel(&work.0, Target::Book, None, Step::Undo).unwrap();
        assert_eq!(read(&work.0.join(BOOK_FILE)).unwrap(), book(""));
    }
}
