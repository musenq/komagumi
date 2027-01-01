//! 使ったフォントの記録（`fonts.lock`）。フォントが入れ替わり、組版が変わることに気づくため。

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::diagnostic::{Diagnostic, Rule};
use crate::font::Fonts;
use crate::{Error, Result};

pub const LOCK_FILE: &str = "fonts.lock";

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Lock {
    /// スタイルの `font` に書いた名前と、中身のSHA-256
    #[serde(default)]
    fonts: BTreeMap<String, String>,
}

fn read(root: &Path) -> Result<Option<Lock>> {
    let path = root.join(LOCK_FILE);
    let name = path.display().to_string();
    match std::fs::read_to_string(&path) {
        Ok(s) => toml::from_str(&s).map(Some).map_err(|e| Error::Syntax { path: name, message: e.to_string() }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(cause) => Err(Error::Io { path: name, cause }),
    }
}

/// 記録と違うフォントを知らせる。記録がないフォントは何も言わない
pub fn check(root: &Path, fonts: &Fonts) -> Vec<Diagnostic> {
    let target = |name: &str| format!("fonts/{name}");
    let lock = match read(root) {
        Ok(lock) => lock.unwrap_or_default(),
        Err(e) => {
            return vec![Diagnostic::new(
                Rule::FontChanged,
                target("*"),
                trf!("{LOCK_FILE} を読めません: {e}", "Cannot read {LOCK_FILE}: {e}"),
                tr!("komagumi lock で作り直してください", "Regenerate it with komagumi lock"),
            )];
        }
    };
    let changed = |f: &&crate::font::Font| lock.fonts.get(&f.name).is_some_and(|hash| hash != f.hash());
    fonts
        .list
        .iter()
        .filter(changed)
        .map(|f| {
            Diagnostic::new(
                Rule::FontChanged,
                target(&f.name),
                trf!(
                    "フォント「{}」の内容が {LOCK_FILE} の記録と異なります。字形や配置が変わるおそれがあります",
                    "Font \"{}\" differs from the version recorded in {LOCK_FILE}. Glyph shapes and text layout may change",
                    f.name
                ),
                tr!(
                    "元のフォントに戻すか、現在のフォントで問題なければ komagumi lock で記録を更新してください",
                    "Restore the original font, or run komagumi lock to update the record if the current font is intended"
                ),
            )
        })
        .collect()
}

/// フォントを記録する。`replace` が偽なら、まだ記録のないフォントだけを足す。書き換えたら真を返す
pub fn update<'a>(root: &Path, used: impl IntoIterator<Item = (&'a str, &'a str)>, replace: bool) -> Result<bool> {
    // 作り直すときは、壊れていてもよい
    let old = if replace { read(root).ok().flatten() } else { read(root)? };
    let mut fonts = if replace { BTreeMap::new() } else { old.as_ref().map(|l| l.fonts.clone()).unwrap_or_default() };
    for (name, hash) in used {
        fonts.entry(name.into()).or_insert_with(|| hash.into());
    }
    if old.is_some_and(|l| l.fonts == fonts) {
        return Ok(false);
    }
    let path = root.join(LOCK_FILE);
    let name = path.display().to_string();
    let body =
        toml::to_string(&Lock { fonts }).map_err(|e| Error::Invalid { path: name.clone(), message: e.to_string() })?;
    let header = tr!(
        "使用フォントの記録（komagumi が自動生成するため手動編集しないでください）",
        "Recorded fonts in use (generated automatically by komagumi; do not edit manually)"
    );
    std::fs::write(&path, format!("# {header}\n{body}")).map_err(|cause| Error::Io { path: name, cause })?;
    Ok(true)
}
