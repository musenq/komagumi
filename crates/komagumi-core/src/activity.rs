//! AIが作品を操作していることを、編集画面に伝える。
//!
//! 作品フォルダの `.komagumi/activity.json` に、最後の操作だけを残す。伝わらなくても作品には影響しないので、
//! 書けないときは何もしない。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::history::{FOLDER, now, private_folder};
use crate::manuscript::BOOK_FILE;

/// AIは操作の合間に考えるので、この間は続いているとみなす（ミリ秒）
const PAUSE: u64 = 20_000;
/// 途中で落ちたものを、いつまでも操作中にしない（ミリ秒）
const LONGEST: u64 = 300_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Activity {
    /// 操作の名前（「原稿を編集する」など）
    pub what: String,
    pub page: Option<u32>,
    /// 作品を書き換える操作か。偽なら、読むか描くだけ
    #[serde(default)]
    pub edits: bool,
    /// 今、動いているか。偽なら終わった操作
    pub running: bool,
    at: u64,
}

fn path(root: &Path) -> PathBuf {
    root.join(FOLDER).join("activity.json")
}

/// 操作している間、持っておく。捨てると終わったことになる
pub struct Working {
    root: PathBuf,
    activity: Activity,
}

/// 操作を始めたことを残す。作品のないフォルダには何も書かない
pub fn start(root: &Path, what: &str, page: Option<u32>, edits: bool) -> Option<Working> {
    if !root.join(BOOK_FILE).exists() {
        return None;
    }
    let activity = Activity { what: what.into(), page, edits, running: true, at: now() };
    let working = Working { root: root.into(), activity };
    working.write();
    Some(working)
}

impl Working {
    /// 終わってからページの番号が分かったときに使う
    pub fn on(&mut self, page: u32) {
        self.activity.page = Some(page);
    }

    fn write(&self) {
        let path = path(&self.root);
        // 読む側が途中の内容を見ないよう、書き終えてから置き換える
        let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
        let _ = private_folder(&self.root.join(FOLDER)).and_then(|()| {
            std::fs::write(&temporary, serde_json::to_vec(&self.activity)?)?;
            std::fs::rename(&temporary, path)
        });
    }
}

impl Drop for Working {
    fn drop(&mut self) {
        self.activity.running = false;
        self.activity.at = now();
        self.write();
    }
}

/// AIが操作しているか、終えたばかりなら、その内容
pub fn current(root: &Path) -> Option<Activity> {
    recent(serde_json::from_slice(&std::fs::read(path(root)).ok()?).ok()?, now())
}

fn recent(activity: Activity, now: u64) -> Option<Activity> {
    let limit = if activity.running { LONGEST } else { PAUSE };
    (now.saturating_sub(activity.at) < limit).then_some(activity)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activity_is_seen_until_it_gets_old() {
        let root = std::env::temp_dir().join(format!("komagumi-activity-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        assert!(start(&root, "検査する", None, false).is_none() && !root.join(FOLDER).exists());
        std::fs::write(root.join(BOOK_FILE), "schema = 1\n").unwrap();
        assert_eq!(current(&root), None);
        let working = start(&root, "編集する", Some(3), true);
        let seen = current(&root).unwrap();
        assert_eq!((seen.what.as_str(), seen.page, seen.edits, seen.running), ("編集する", Some(3), true, true));
        let mut working = working.unwrap();
        working.on(4);
        drop(working);
        let seen = current(&root).unwrap();
        assert!(!seen.running && seen.page == Some(4));
        assert_eq!(recent(seen.clone(), seen.at + PAUSE), None);
        // 途中で落ちたもの
        let stuck = Activity { running: true, ..seen };
        assert!(recent(stuck.clone(), stuck.at + PAUSE).is_some());
        assert_eq!(recent(stuck.clone(), stuck.at + LONGEST), None);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
