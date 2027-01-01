//! 新しい作品と、新しいページのひな形。

use std::path::Path;

use crate::edit::{error, parse_document};
use crate::manuscript::BOOK_FILE;
use crate::{Error, Result};

const BOOK: &str = r#"schema = 1
title = "新しい作品"
# authors = ["作者の名前"]   # PDFと電子書籍に入る

[page]
size = [182, 257]        # B5
bleed = 3
direction = "rtl"

[styles.normal]
font = "antique"
size = 20

[styles.shout]
font = "gothic"
size = 28
line_height = 1.25
shapes = ["burst"]       # トゲのフキダシは、style を書かなくてもこの書体になる
"#;

/// 新しいページの中身
pub const PAGE: &str = r#"schema = 1

[layout]
rows = [
  { height = 3, panels = ["p1"], slant = 8 },
  { height = 2, panels = ["p2", "p3"] },
]

[[panel]]
id = "p1"
# image = "assets/cut01.png"

[[panel]]
id = "p2"

[[panel]]
id = "p3"

[[balloon]]
id = "b1"
panel = "p1"
at = [0.75, 0.40]
tail_to = [0.45, 0.70]
text = """
ここに
セリフを
書きます。"""
"#;

const GUIDE: &str = "# マンガの原稿\n\n\
komagumi の作品フォルダ。`komagumi format` で原稿の書き方を確認してから `pages/` を編集する。\n\
編集したら `komagumi check` で検査し、`komagumi render <ページ番号>` で描いて `out/` の画像を目で確かめる。\n\n\
komagumi のMCPが使えるときは、同じ働きのツール（get_format、apply_edits、replace_page、check、render_page、export）を使い、\
原稿のファイルを直接書き換えない。人が同時に直しても上書きせず、元に戻せる。\n";

/// ひな形を作る。題名を省くと「新しい作品」になる。今あるファイルは書き換えない
pub fn create(dir: &Path, title: Option<&str>) -> Result<()> {
    if dir.join(BOOK_FILE).exists() {
        return Err(error(format!("{} には、すでに作品があります", dir.display())));
    }
    let mut book = parse_document(BOOK)?;
    if let Some(title) = title {
        book["title"] = toml_edit::value(title);
    }
    let io = |path: &Path, cause| Error::Io { path: path.display().to_string(), cause };
    for d in ["pages", "assets"] {
        let d = dir.join(d);
        std::fs::create_dir_all(&d).map_err(|e| io(&d, e))?;
    }
    for (name, body) in [
        (BOOK_FILE, book.to_string().as_str()),
        ("pages/001.toml", PAGE),
        ("AGENTS.md", GUIDE),
        ("CLAUDE.md", "@AGENTS.md\n"),
        (".gitignore", "out/\n"),
    ] {
        let path = dir.join(name);
        if !path.exists() {
            std::fs::write(&path, body).map_err(|e| io(&path, e))?;
        }
    }
    Ok(())
}
