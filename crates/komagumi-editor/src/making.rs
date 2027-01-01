//! 新しい作品と、絵のファイルの追加。

use std::path::{Path, PathBuf};

use komagumi_core::font::Fonts;
use komagumi_core::manuscript::{Language, inside};
use komagumi_core::{starter, tr, trf};

/// 使えるフォントの種類
pub const FONTS: [&str; 3] = ["ttf", "otf", "ttc"];
/// 使える絵の種類
pub const IMAGES: [&str; 4] = ["png", "jpg", "jpeg", "webp"];

pub fn is_image(path: &Path) -> bool {
    let kind = path.extension().and_then(|e| e.to_str()).unwrap_or_default();
    IMAGES.iter().any(|i| i.eq_ignore_ascii_case(kind))
}

/// `place` の中に、題名と同じ名前のフォルダを作り、ひな形を入れる
pub fn create(place: &Path, title: &str, language: Language) -> Result<PathBuf, String> {
    let title = title.trim();
    if title.is_empty() {
        return Err(tr!("作品名を入力してください", "Enter a title").into());
    }
    // Windowsでフォルダの名前に使えない文字は、どのPCでも断る。作品をほかのPCへ移せるようにするため
    if title.ends_with('.') || title.chars().any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c)) {
        return Err(tr!(
            "作品名に < > : \" / \\ | ? * や末尾の . は使用できません",
            "Title cannot contain < > : \" / \\ | ? * or end with a dot (.)"
        )
        .into());
    }
    let root = place.join(title);
    // 関係のないファイルに混ぜない
    if std::fs::read_dir(&root).is_ok_and(|mut entries| entries.next().is_some()) {
        return Err(trf!(
            "{} は既に使用されています。別の名前にしてください",
            "{} is already in use. Choose another name",
            root.display()
        ));
    }
    starter::create(&root, Some(title), language).map_err(|e| e.to_string())?;
    Ok(root)
}

/// 絵を作品で使えるようにし、原稿に書くパスを返す。作品フォルダの外にあれば `assets` にコピーする
pub fn add_image(root: &Path, file: &Path) -> Result<String, String> {
    if !is_image(file) {
        return Err(trf!(
            "{} は対応していない形式です。PNG・JPEG・WebP画像を選択してください",
            "Unsupported format: {}. Choose a PNG, JPEG, or WebP image",
            file.display()
        ));
    }
    bring(root, file, "assets")
}

/// 作品フォルダの外にあり、使うにはコピーがいるか
pub fn is_outside(root: &Path, file: &Path) -> bool {
    let real = |path: &Path| std::fs::canonicalize(path).ok();
    !real(root).zip(real(file)).is_some_and(|(home, file)| file.starts_with(home))
}

/// フォントを作品で使えるようにし、設定に書くパスを返す。作品フォルダの外にあれば `fonts` にコピーする
pub fn add_font(root: &Path, file: &Path) -> Result<String, String> {
    // 使えないファイルをコピーしないよう、先に読んでみる
    Fonts::default().load(&file.to_string_lossy(), root).map_err(|e| e.to_string())?;
    bring(root, file, "fonts")
}

/// 作品フォルダの外にあるファイルを `place` にコピーし、作品フォルダからのパスを返す
fn bring(root: &Path, file: &Path, place: &str) -> Result<String, String> {
    let real = |path: &Path| {
        std::fs::canonicalize(path).map_err(|e| trf!("{} を開けません: {e}", "Could not open {}: {e}", path.display()))
    };
    let (home, from) = (real(root)?, real(file)?);
    if let Ok(path) = from.strip_prefix(&home) {
        return written(path);
    }
    let folder = root.join(place);
    let failed = |e: std::io::Error| trf!("{} にコピーできません: {e}", "Could not copy to {}: {e}", folder.display());
    std::fs::create_dir_all(&folder).map_err(failed)?;
    let data = std::fs::read(&from).map_err(failed)?;
    let part = |p: Option<&std::ffi::OsStr>| p.unwrap_or_default().to_string_lossy().into_owned();
    let (stem, kind) = (part(file.file_stem()), part(file.extension()));
    // 同じ名前の別の絵を消さないよう、番号を付ける
    for n in 1.. {
        let name = if n == 1 { format!("{stem}.{kind}") } else { format!("{stem}-{n}.{kind}") };
        let to = folder.join(&name);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&to) {
            Ok(mut new) => {
                if let Err(e) = std::io::Write::write_all(&mut new, &data) {
                    let _ = std::fs::remove_file(&to);
                    return Err(failed(e));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                // 前にコピーした同じ絵なら、それを使う
                if !std::fs::read(&to).is_ok_and(|old| old == data) {
                    continue;
                }
            }
            Err(e) => return Err(failed(e)),
        }
        return written(&Path::new(place).join(name));
    }
    unreachable!("no number is left")
}

/// 原稿には、どのPCでも読める `/` 区切りで書く
fn written(path: &Path) -> Result<String, String> {
    let parts: Option<Vec<_>> = path.iter().map(|p| p.to_str()).collect();
    parts.filter(|_| inside(path)).map(|p| p.join("/")).ok_or_else(|| {
        trf!(
            "{} は使用できないファイル名です。名前を変更してください",
            "Invalid file name: {}. Rename the file and try again",
            path.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use komagumi_core::{Project, arrange};

    use super::*;
    use crate::testing::Work;

    #[test]
    fn new_work_is_ready_to_use() {
        let work = Work::new("create");
        let root = create(&work.0, " 雨の日 ", Language::Ja).unwrap();
        assert!(root.ends_with("雨の日"));
        let project = Project::open(&root).unwrap();
        assert_eq!(project.book.title, "雨の日");
        assert!(arrange(&project, &project.page(1).unwrap()).unwrap().diagnostics.is_empty());
        assert!(create(&work.0, "雨の日", Language::Ja).unwrap_err().contains("既に使用されています"));
        for bad in ["", "  ", "a/b", "a:b", "..", "a."] {
            assert!(create(&work.0, bad, Language::Ja).is_err(), "{bad}");
        }
        let project = Project::open(create(&work.0, "Rainy Day", Language::En).unwrap()).unwrap();
        assert_eq!((project.book.title.as_str(), project.book.language), ("Rainy Day", Language::En));
        let page = project.page(1).unwrap();
        assert!(page.balloons[0].horizontal && arrange(&project, &page).unwrap().diagnostics.is_empty());
    }

    #[test]
    fn pictures_are_copied_without_replacing_others() {
        let (work, other) = (Work::new("assets"), Work::new("other"));
        let add = |name: &str| add_image(&work.0, &other.0.join(name));
        other.write("絵 1.PNG", "a");
        assert_eq!(add("絵 1.PNG").unwrap(), "assets/絵 1.PNG");
        // 同じ絵は増やさず、同じ名前の別の絵は番号を付ける
        assert_eq!(add("絵 1.PNG").unwrap(), "assets/絵 1.PNG");
        other.write("絵 1.PNG", "b");
        assert_eq!(add("絵 1.PNG").unwrap(), "assets/絵 1-2.PNG");
        assert_eq!(fs::read_to_string(work.0.join("assets/絵 1.PNG")).unwrap(), "a");
        // 作品の中の絵は、そのまま使う
        work.write("pages/cut.webp", "c");
        assert_eq!(add_image(&work.0, &work.0.join("pages/cut.webp")).unwrap(), "pages/cut.webp");
        assert!(add("komagumi.toml").is_err() && add("none.png").is_err());
    }

    #[test]
    fn only_readable_fonts_are_brought_in() {
        let (work, other) = (Work::new("fonts"), Work::new("other-fonts"));
        let font = Path::new(env!("CARGO_MANIFEST_DIR")).join("../komagumi-core/fonts/ShipporiAntique-Regular.ttf");
        assert_eq!(add_font(&work.0, &font).unwrap(), "fonts/ShipporiAntique-Regular.ttf");
        assert!(work.0.join("fonts/ShipporiAntique-Regular.ttf").exists());
        other.write("壊れた.ttf", "x");
        assert!(add_font(&work.0, &other.0.join("壊れた.ttf")).is_err());
        assert!(!work.0.join("fonts/壊れた.ttf").exists());
    }
}
