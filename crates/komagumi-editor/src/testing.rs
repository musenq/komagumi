//! テスト用の作品。使い終わると消える

use std::fs;
use std::path::PathBuf;

use komagumi_core::manuscript::BOOK_FILE;

pub const PAGE: &str = r#"schema = 1
[layout]
rows = [{ height = 1, panels = ["p1", "p2"] }]
[[panel]]
id = "p1"
[[panel]]
id = "p2"
[[balloon]]
id = "b1"
panel = "p1"
at = [0.5, 0.5]
text = "おはよう"
[[balloon]]
id = "b2"
panel = "p2"
at = [0.5, 0.5]
text = "こんにちは"
"#;

pub struct Work(pub PathBuf);

impl Work {
    pub fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("komagumi-editor-{name}-{}", std::process::id()));
        fs::create_dir_all(root.join("pages")).unwrap();
        let work = Self(root);
        work.write(BOOK_FILE, "schema = 1\ntitle = \"試し\"\n");
        work.write("pages/001.toml", PAGE);
        work.write("pages/002.toml", PAGE);
        work
    }

    pub fn write(&self, name: &str, source: &str) {
        fs::write(self.0.join(name), source).unwrap();
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
