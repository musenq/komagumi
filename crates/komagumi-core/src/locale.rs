//! 画面とメッセージの言葉。作品の言葉（`Book::language`）とは別に決める。
//!
//! 文は、使う場所に日本語と英語を並べて書く。片方だけを直したときに気付きやすく、
//! 埋め込む値の間違いはコンパイルで見つかる。英語の用語は `docs/english.md` にそろえる。

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::manuscript::Language;

/// 言葉を指定する環境変数。`en` か `ja`
pub const VARIABLE: &str = "KOMAGUMI_LANG";

static ENGLISH: AtomicBool = AtomicBool::new(false);

thread_local! {
    static HERE: Cell<Option<bool>> = const { Cell::new(None) };
}

/// 英語で表示するか
pub fn english() -> bool {
    HERE.get().unwrap_or_else(|| ENGLISH.load(Ordering::Relaxed))
}

/// 今の言葉。新しい作品の言葉の、はじめの値にも使う
pub fn language() -> Language {
    if english() { Language::En } else { Language::Ja }
}

/// 全体の言葉を決める
pub fn speak(language: Language) {
    ENGLISH.store(language == Language::En, Ordering::Relaxed);
}

/// 持っている間だけ、このスレッドの言葉を変える。同時に動くほかのテストに影響させないために使う
pub struct Here;

impl Here {
    pub fn speak(language: Language) -> Self {
        HERE.set(Some(language == Language::En));
        Self
    }
}

impl Drop for Here {
    fn drop(&mut self) {
        HERE.set(None);
    }
}

/// 起動したときに、環境変数で言葉を決める。英語化が終わるまでは、指定がなければ日本語
pub fn start() {
    if let Some(language) = std::env::var(VARIABLE).ok().and_then(|v| read(&v)) {
        speak(language);
    }
}

/// `en`、`en-US`、`ja_JP.UTF-8` のような書き方を読む
fn read(name: &str) -> Option<Language> {
    match name.trim().split(['-', '_', '.']).next()?.to_ascii_lowercase().as_str() {
        "ja" => Some(Language::Ja),
        "en" => Some(Language::En),
        _ => None,
    }
}

/// 日本語と英語の文から、今の言葉の `&'static str` を選ぶ
#[macro_export]
macro_rules! tr {
    ($ja:literal, $en:literal $(,)?) => {
        if $crate::locale::english() { $en } else { $ja }
    };
}

/// 値を埋め込む文。日本語と英語の書式の後に、`format!` と同じように値を書く。
/// 英語で順番が変わるときは、`{0}` のように番号を付ける
#[macro_export]
macro_rules! trf {
    ($ja:literal, $en:literal $(, $($value:tt)*)?) => {
        if $crate::locale::english() { format!($en $(, $($value)*)?) } else { format!($ja $(, $($value)*)?) }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_follow_the_chosen_language() {
        let (count, name) = (3, "b1");
        let say = || [tr!("コマ", "Panel").to_owned(), trf!("{name}：{0}件", "{0} in {name}", count)];
        assert_eq!(say(), ["コマ", "b1：3件"]);
        let here = Here::speak(Language::En);
        assert_eq!(say(), ["Panel", "3 in b1"]);
        // ほかのスレッドは変わらない
        assert!(!std::thread::spawn(english).join().unwrap());
        drop(here);
        assert_eq!(say(), ["コマ", "b1：3件"]);
    }

    #[test]
    fn names_of_languages_are_read() {
        for (name, language) in [
            ("en", Some(Language::En)),
            ("en-US", Some(Language::En)),
            ("ja_JP.UTF-8", Some(Language::Ja)),
            ("JA", Some(Language::Ja)),
            ("fr", None),
            ("", None),
        ] {
            assert_eq!(read(name), language, "{name}");
        }
    }
}
