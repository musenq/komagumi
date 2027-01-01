//! 新しい作品と、新しいページのひな形。

use std::path::Path;

use crate::edit::{error, parse_document};
use crate::manuscript::{BOOK_FILE, Language};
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

const BOOK_EN: &str = r#"schema = 1
language = "en"
title = "My Comic"
# authors = ["Your Name"]  # PDFと電子書籍に入る

[page]
size = [168.275, 260.35] # アメリカのコミックス（6.625 × 10.25インチ）
bleed = 3.175            # 1/8インチ
direction = "ltr"
gutter = { rows = 4, panels = 4 }

[styles.normal]
font = "comic"
size = 14
line_height = 1.15
uppercase = true         # 全部大文字で組む。原稿は、ふつうの書き方でよい

[styles.shout]
font = "bangers"
size = 22
line_height = 1.1
uppercase = true
shapes = ["burst", "none"] # 叫びと描き文字は、style を書かなくてもこの書体になる
"#;

/// 新しいページの中身
pub fn page(language: Language) -> &'static str {
    match language {
        Language::Ja => PAGE,
        Language::En => PAGE_EN,
    }
}

/// 足したばかりのフキダシに入れておく文
pub fn text(language: Language) -> &'static str {
    match language {
        Language::Ja => "セリフ",
        Language::En => "Text",
    }
}

/// 足したばかりの題名に入れておく文
pub fn title(language: Language) -> &'static str {
    match language {
        Language::Ja => "題名",
        Language::En => "Title",
    }
}

/// まだ書いていないとみなすセリフ。足したときの初めの文と、ひな形の文
pub fn is_blank(written: &str) -> bool {
    let bare: String = written.split_whitespace().collect();
    let first = Language::ALL.into_iter().flat_map(|l| [text(l), title(l)]);
    bare.is_empty() || first.chain(["ここにセリフを書きます。", "Writeyourdialoguehere."]).any(|t| t == bare)
}

const PAGE_EN: &str = r#"schema = 1

[layout]
rows = [
  { height = 3, panels = ["p1"] },
  { height = 2, panels = ["p2", "p3"] },
]

[[panel]]
id = "p1"
# image = "assets/panel01.png"

[[panel]]
id = "p2"

[[panel]]
id = "p3"

[[balloon]]
id = "b1"
panel = "p1"
at = [0.28, 0.30]
tail_to = [0.50, 0.65]
text = "Write your dialogue here."
"#;

const PAGE: &str = r#"schema = 1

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

const GUIDE_EN: &str = "\nこの作品は英語（`language = \"en\"`）。セリフは英語で、大文字と小文字をふつうに書き、強調する言葉は `**` で囲む。\n\
改行は入れなくてよい。フキダシの形に合わせて折られる。\n";

/// ひな形を作る。題名を省くと「新しい作品」か「My Comic」になる。今あるファイルは書き換えない
pub fn create(dir: &Path, title: Option<&str>, language: Language) -> Result<()> {
    if dir.join(BOOK_FILE).exists() {
        return Err(error(format!("{} には、すでに作品があります", dir.display())));
    }
    let (book, guide) = match language {
        Language::Ja => (BOOK, GUIDE.to_owned()),
        Language::En => (BOOK_EN, format!("{GUIDE}{GUIDE_EN}")),
    };
    let mut book = parse_document(book)?;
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
        ("pages/001.toml", page(language)),
        ("AGENTS.md", &guide),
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
