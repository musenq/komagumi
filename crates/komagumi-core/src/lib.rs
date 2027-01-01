//! 原稿（TOML）を読み、コマ割りと組版をして、描画に依存しない「シーン」を作る。検査と編集もここで行う。
//!
//! 単位はミリメートル。原点は仕上がり線の左上、yは下向き。

#[macro_use]
pub mod locale;

pub mod activity;
pub mod adjust;
pub mod balloon;
pub mod check;
pub mod compose;
pub mod diagnostic;
pub mod edit;
pub mod edit_book;
mod edition;
pub mod figure;
pub mod fit;
pub mod font;
pub mod history;
mod latin;
pub mod layout;
pub mod lines;
pub mod lock;
pub mod manuscript;
pub mod overlay;
pub mod overview;
pub mod pages;
mod phrase;
pub mod press;
pub mod protect;
pub mod scene;
pub mod schema;
pub mod script;
pub mod show;
pub mod spread;
pub mod starter;
pub mod templates;
pub mod text;

pub use compose::{arrange, compose};
pub use diagnostic::Diagnostic;
pub use manuscript::{Book, Page, Project};
pub use scene::Scene;

/// 原稿形式の説明（日本語と英語）
pub const FORMAT_GUIDES: [&str; 2] = [include_str!("format.md"), include_str!("format.en.md")];

/// 表示言語に合わせた、原稿形式の説明（`komagumi format` で表示する）
pub fn format_guide() -> &'static str {
    let [ja, en] = FORMAT_GUIDES;
    if locale::english() { en } else { ja }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    // `source` という名前にすると、原因が2回表示される
    #[error("{}", trf!("{}: 読み書きできません: {}", "{}: cannot be read or written: {}", .path, .cause))]
    Io { path: String, cause: std::io::Error },
    #[error("{}", trf!(
        "{} に作品設定（komagumi.toml）がありません。作品フォルダ内で実行するか、-p で作品フォルダを指定してください。\
         新規作成する場合は komagumi new（MCPでは create_project）を使用します",
        "There are no project settings (komagumi.toml) in {}. Run the command inside a project folder, or specify the project folder with -p. \
         To make a new project, use komagumi new (create_project in MCP)",
        .0
    ))]
    NoProject(String),
    #[error("{}", trf!(
        "{} がありません（既存のページ: {}）。追加する場合は komagumi add（MCPでは create_page）を使用します",
        "{} does not exist (existing pages: {}). To add a page, use komagumi add (create_page in MCP)",
        .path, .known
    ))]
    NoPage { path: String, known: String },
    #[error("{}", trf!("{}: 書式が正しくありません\n{}", "{}: the format is not valid\n{}", .path, .message))]
    Syntax { path: String, message: String },
    #[error("{path}: {message}")]
    Invalid { path: String, message: String },
    #[error("{0}")]
    Edit(String),
    #[error("{}", trf!(
        "{}ページは既に存在します。内容を書き換える場合は編集コマンドを、途中に挿入する場合は末尾に追加してから komagumi move（MCPでは move_page）を使用してください",
        "Page {} already exists. To change its content, use the edit commands; to insert a page in the middle, add it at the end and then use komagumi move (move_page in MCP)",
        .0
    ))]
    PageExists(u32),
    #[error("{}", trf!(
        "{0}ページは編集ロック中のため変更できません。完成済みのページとして保護されています。修正が必要な場合は、ユーザーがロックを解除してください\
         （エディタでこのページを選択して「ロックを解除」を押すか、komagumi protect {0} --off を実行）。AI側で勝手に解除せず、ユーザーに確認してください",
        "Page {0} is locked and cannot be changed. It is protected as a finished page. If it needs a fix, the user should unlock it \
         (select the page in the editor and press \"Unlock\", or run komagumi protect {0} --off). If you are an AI, do not unlock it yourself; ask the user",
        .0
    ))]
    Locked(u32),
    #[error("{}", trf!("コマ「{}」が見つかりません（存在するコマ: {}）", "Panel \"{}\" was not found (existing panels: {})", .id, .known))]
    NoPanel { id: String, known: String },
}

pub type Result<T> = std::result::Result<T, Error>;
