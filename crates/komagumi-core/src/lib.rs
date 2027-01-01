//! 原稿（TOML）を読み、コマ割りと組版をして、描画に依存しない「シーン」を作る。検査と編集もここで行う。
//!
//! 単位はミリメートル。原点は仕上がり線の左上、yは下向き。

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

/// 原稿形式の説明（`komagumi format` で表示する）
pub const FORMAT_GUIDE: &str = include_str!("format.md");

#[derive(Debug, thiserror::Error)]
pub enum Error {
    // `source` という名前にすると、原因が2回表示される
    #[error("{path}: 読み書きできません: {cause}")]
    Io { path: String, cause: std::io::Error },
    #[error(
        "{0} に作品（komagumi.toml）がありません。作品フォルダの中で実行するか、-p で作品フォルダを指定してください。\
         新しく作るなら komagumi new（MCPでは create_project）を使います"
    )]
    NoProject(String),
    #[error("{path} がありません（あるページ: {known}）。足すなら komagumi add（MCPでは create_page）を使います")]
    NoPage { path: String, known: String },
    #[error("{path}: 書式が正しくありません\n{message}")]
    Syntax { path: String, message: String },
    #[error("{path}: {message}")]
    Invalid { path: String, message: String },
    #[error("{0}")]
    Edit(String),
    #[error(
        "{0}ページは、すでにあります。書き換えるなら編集命令を、間に入れるなら、最後に足してから komagumi move（MCPでは move_page）を使ってください"
    )]
    PageExists(u32),
    #[error(
        "{0}ページは編集ロック中なので、変えていません。人が仕上がったと決めたページです。直すときは、人がロックを外します\
         （編集画面でこのページを選び「ロックを外す」を押すか、komagumi protect {0} --off）。AIは自分で外さず、人に頼んでください"
    )]
    Locked(u32),
    #[error("コマ「{id}」がありません（あるもの: {known}）")]
    NoPanel { id: String, known: String },
}

pub type Result<T> = std::result::Result<T, Error>;
