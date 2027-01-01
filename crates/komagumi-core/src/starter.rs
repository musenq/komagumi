//! 新しい作品と、新しいページのひな形。

use std::path::Path;

use crate::edit::{error, parse_document};
use crate::manuscript::{BOOK_FILE, Language};
use crate::{Error, Result};

const BOOK: &str = r#"schema = 1
title = "新しい作品"
# authors = ["作者名"]   # PDFと電子書籍のメタデータに反映されます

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
shapes = ["burst"]       # トゲのフキダシで style を省略すると、このスタイルが適用されます
"#;

const BOOK_EN: &str = r#"schema = 1
language = "en"
title = "My Comic"
# authors = ["Your Name"]  # PDFと電子書籍のメタデータに反映されます

[page]
size = [168.275, 260.35] # アメコミ判（6.625 × 10.25インチ）
bleed = 3.175            # 1/8インチ
direction = "ltr"
gutter = { rows = 4, panels = 4 }

[styles.normal]
font = "comic"
size = 14
line_height = 1.15
uppercase = true         # すべて大文字で組みます（原稿は通常どおり大文字・小文字で記述できます）

[styles.shout]
font = "bangers"
size = 22
line_height = 1.1
uppercase = true
shapes = ["burst", "none"] # 叫びと描き文字で style を省略すると、このスタイルが適用されます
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

const GUIDE: &str = "# マンガ原稿\n\n\
komagumi の作品フォルダです。`komagumi format` で原稿フォーマットを確認してから `pages/` を編集してください。\n\
編集後は `komagumi check` で検査し、`komagumi render <ページ番号>` で描画して `out/` の出力画像を目視確認してください。\n\n\
komagumi のMCPサーバーを利用できる環境では、対応するツール（get_format、apply_edits、replace_page、check、render_page、export）を使い、\
原稿ファイルを直接書き換えないでください。人との同時編集による上書きを防ぎ、履歴から元に戻せるようになります。\n";

const GUIDE_EN: &str = "\nこの作品は英語版（`language = \"en\"`）です。セリフは英語で通常どおり大文字・小文字を使い分けて記述し、強調する語句は `**` で囲んでください。\n\
手動の改行は不要です。フキダシの形に合わせて自動で折り返されます。\n";

/// ひな形を作る。題名を省くと「新しい作品」か「My Comic」になる。今あるファイルは書き換えない
pub fn create(dir: &Path, title: Option<&str>, language: Language) -> Result<()> {
    if dir.join(BOOK_FILE).exists() {
        return Err(error(format!("{} にはすでに作品が存在します", dir.display())));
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
