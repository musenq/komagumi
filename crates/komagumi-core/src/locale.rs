//! 画面とメッセージの言葉。作品の言葉（`Book::language`）とは別に決める。
//!
//! 文は、使う場所に日本語と英語を並べて書く。片方だけを直したときに気付きやすく、
//! 埋め込む値の間違いはコンパイルで見つかる。英語の用語は `docs/english.md` にそろえる。

use std::cell::Cell;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::manuscript::Language;

/// 言葉を指定する環境変数。`en` か `ja`
pub const VARIABLE: &str = "KOMAGUMI_LANG";
/// 選んだ言葉を入れるファイルの中の名前
const KEY: &str = "language";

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

/// 全体の言葉を決める。`Here` を持っているスレッドでは、そのスレッドだけの言葉を変える
pub fn speak(language: Language) {
    if HERE.get().is_some() {
        HERE.set(Some(language == Language::En));
        return;
    }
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

/// 起動したときに、言葉を決める。環境変数、エディタで選んだ言葉、OSの言葉の順に見る
pub fn start() {
    let given = std::env::var(VARIABLE).ok().and_then(|v| read(&v));
    let chosen = || file().and_then(|f| chosen(&f));
    speak(given.or_else(chosen).unwrap_or_else(detect));
}

/// OSの言葉。日本語でなければ英語にする
pub fn detect() -> Language {
    usual(sys_locale::get_locales(), windows)
}

/// `names` は、OSで選ばれている言葉を、好む順に並べたもの。コンテナやWSLのように、決まっていない（`C`）ときは `outside` に聞く
fn usual(names: impl Iterator<Item = String>, outside: impl Fn() -> Option<String>) -> Language {
    let unset = |name: &String| matches!(name.split(['.', '-', '_']).next(), None | Some("" | "C" | "POSIX"));
    let name = names.into_iter().find(|name| !unset(name)).or_else(outside);
    name.and_then(|name| read(&name)).unwrap_or(Language::En)
}

/// WSLの中で動いているか
pub fn in_wsl() -> bool {
    cfg!(target_os = "linux")
        && std::fs::read_to_string("/proc/sys/kernel/osrelease").is_ok_and(|s| s.to_lowercase().contains("microsoft"))
}

/// WSLなら、Windowsで選ばれている言葉
fn windows() -> Option<String> {
    if !in_wsl() {
        return None;
    }
    let ask = |program| {
        Command::new(program)
            .args(["query", r"HKCU\Control Panel\International", "/v", "LocaleName"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
    };
    // AIのアプリから起動すると、WindowsのフォルダがPATHにないことがある
    let mut asked = ask("reg.exe").or_else(|_| ask("/mnt/c/Windows/System32/reg.exe")).ok()?;
    // ふつうは0.05秒もかからない。返事がなくても、起動を止めない
    let limit = Instant::now() + Duration::from_secs(1);
    while asked.try_wait().ok()?.is_none() {
        if Instant::now() > limit {
            let _ = asked.kill();
            let _ = asked.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let mut answer = String::new();
    asked.stdout.take()?.read_to_string(&mut answer).ok()?;
    let line = answer.lines().find(|l| l.contains("LocaleName"))?;
    line.split_whitespace().last().map(Into::into)
}

/// 選んだ言葉を入れるファイル。作品ではなく、使う人ごとに1つ
pub fn file() -> Option<PathBuf> {
    let set = |name| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let folder = if cfg!(windows) {
        set("APPDATA")
    } else if cfg!(target_os = "macos") {
        std::env::home_dir().map(|home| home.join("Library/Application Support"))
    } else {
        set("XDG_CONFIG_HOME").or_else(|| std::env::home_dir().map(|home| home.join(".config")))
    };
    folder.map(|folder| folder.join("komagumi").join("settings.toml"))
}

/// 選んである言葉。選んでいないか、読めなければ `None`
pub fn chosen(file: &Path) -> Option<Language> {
    let settings: toml::Table = std::fs::read_to_string(file).ok()?.parse().ok()?;
    read(settings.get(KEY)?.as_str()?)
}

/// 選んだ言葉を、次からも使うように書いておく。`None` なら、OSに合わせるのに戻す
pub fn choose(file: &Path, language: Option<Language>) -> std::io::Result<()> {
    // 読めない中身は、書き直す
    let written = std::fs::read_to_string(file).unwrap_or_default();
    let mut settings = written.parse::<toml_edit::DocumentMut>().unwrap_or_default();
    match language {
        Some(language) => settings[KEY] = toml_edit::value(language.code()),
        None => _ = settings.remove(KEY),
    }
    std::fs::create_dir_all(file.parent().unwrap_or(Path::new("")))?;
    std::fs::write(file, settings.to_string())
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

    #[test]
    fn the_language_follows_the_system() {
        let pick = |names: &[&str], outside: Option<&str>| {
            usual(names.iter().map(|n| n.to_string()), || outside.map(Into::into))
        };
        assert_eq!(pick(&["ja-JP"], None), Language::Ja);
        assert_eq!(pick(&["ja", "en-US"], None), Language::Ja);
        assert_eq!(pick(&["en-US", "ja"], None), Language::En);
        assert_eq!(pick(&["fr-FR", "ja"], None), Language::En);
        // 決まっていないときだけ、外（WSLならWindows）に聞く
        for unset in [&["C"][..], &["C.UTF-8"], &["POSIX"], &[""], &[]] {
            assert_eq!(pick(unset, Some("ja-JP")), Language::Ja, "{unset:?}");
            assert_eq!(pick(unset, Some("de-DE")), Language::En, "{unset:?}");
            assert_eq!(pick(unset, None), Language::En, "{unset:?}");
        }
        assert_eq!(pick(&["en-US"], Some("ja-JP")), Language::En);
        assert_eq!(pick(&["C", "ja-JP"], None), Language::Ja);
    }

    #[test]
    fn the_chosen_language_is_kept() {
        let root = std::env::temp_dir().join(format!("komagumi-locale-{}", std::process::id()));
        let file = root.join("komagumi/settings.toml");
        assert_eq!(chosen(&file), None);
        choose(&file, Some(Language::En)).unwrap();
        assert_eq!(chosen(&file), Some(Language::En));
        // ほかの項目は消さない
        std::fs::write(&file, "language = \"en\"\nother = 1 # 注\n").unwrap();
        choose(&file, Some(Language::Ja)).unwrap();
        assert_eq!(chosen(&file), Some(Language::Ja));
        choose(&file, None).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "other = 1 # 注\n");
        // 壊れていても、選び直せる
        std::fs::write(&file, "language = ").unwrap();
        assert_eq!(chosen(&file), None);
        choose(&file, Some(Language::En)).unwrap();
        assert_eq!(chosen(&file), Some(Language::En));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
