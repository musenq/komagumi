//! 原稿（TOML）を読み、コマ割りと組版をして、描画に依存しない「シーン」を作る。検査と編集もここで行う。
//!
//! 単位はミリメートル。原点は仕上がり線の左上、yは下向き。

pub mod balloon;
pub mod check;
pub mod compose;
pub mod diagnostic;
pub mod edit;
pub mod edit_book;
pub mod fit;
pub mod font;
pub mod layout;
pub mod lock;
pub mod manuscript;
pub mod overlay;
pub mod scene;
pub mod schema;
pub mod show;
pub mod text;

pub use compose::{arrange, compose};
pub use diagnostic::Diagnostic;
pub use manuscript::{Book, Page, Project};
pub use scene::Scene;

/// 原稿形式の説明（`komagumi format` で表示する）
pub const FORMAT_GUIDE: &str = include_str!("format.md");

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{path}: 読み込めません: {source}")]
    Io { path: String, source: std::io::Error },
    #[error("{path}: 書式が正しくありません\n{message}")]
    Syntax { path: String, message: String },
    #[error("{path}: {message}")]
    Invalid { path: String, message: String },
    #[error("{0}")]
    Edit(String),
    #[error("{0}ページは、すでにあります。書き換えるときは編集命令を使ってください")]
    PageExists(u32),
    #[error("コマ「{id}」がありません（あるもの: {known}）")]
    NoPanel { id: String, known: String },
}

pub type Result<T> = std::result::Result<T, Error>;
