//! 電子書籍の中身を読み直し、ページの並び、表紙、目次を調べる。

use std::collections::BTreeMap;
use std::path::PathBuf;

use image::{Rgba, RgbaImage};
use komagumi_core::Project;
use komagumi_render::export::{Export, Kind, export};

/// 一時フォルダに作る作品
struct Work(PathBuf);

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 圧縮していないzipを読む。名前と中身を、入っている順に返す
fn unzip(data: &[u8]) -> Vec<(String, Vec<u8>)> {
    let number = |at: usize, size: usize| data[at..at + size].iter().rev().fold(0, |n, b| n << 8 | usize::from(*b));
    let end = data.len() - 22;
    assert_eq!(&data[end..end + 4], b"PK\x05\x06");
    let (count, mut at) = (number(end + 10, 2), number(end + 16, 4));
    let mut files = vec![];
    for _ in 0..count {
        assert_eq!(&data[at..at + 4], b"PK\x01\x02");
        let (crc, size, name, start) = (number(at + 16, 4), number(at + 24, 4), number(at + 28, 2), number(at + 42, 4));
        let label = String::from_utf8(data[at + 46..at + 46 + name].to_vec()).unwrap();
        assert_eq!(&data[start..start + 4], b"PK\x03\x04");
        assert_eq!(&data[start + 30..start + 30 + name], label.as_bytes());
        let content = data[start + 30 + name..start + 30 + name + size].to_vec();
        assert_eq!(crc32fast::hash(&content) as usize, crc, "{label}");
        files.push((label, content));
        at += 46 + name;
    }
    assert_eq!(at, end);
    files
}

struct Book {
    files: BTreeMap<String, Vec<u8>>,
    notes: Vec<String>,
}

impl Book {
    fn text(&self, name: &str) -> &str {
        std::str::from_utf8(&self.files[name]).unwrap()
    }

    /// ページの名前と置く側を、読む順に
    fn spine(&self) -> Vec<(String, String)> {
        let opf = roxmltree::Document::parse(self.text("item/standard.opf")).unwrap();
        let refs = opf.descendants().filter(|n| n.has_tag_name(("http://www.idpf.org/2007/opf", "itemref")));
        let side = |s: &str| s.rsplit('-').next().unwrap().to_owned();
        refs.map(|n| (n.attribute("idref").unwrap()[2..].to_owned(), side(n.attribute("properties").unwrap())))
            .collect()
    }

    /// 目次の行き先と名前
    fn contents(&self) -> Vec<(String, String)> {
        let options = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
        let text = self.text("item/navigation-documents.xhtml");
        let nav = roxmltree::Document::parse_with_options(text, options).unwrap();
        let links = nav.descendants().filter(|n| n.tag_name().name() == "a");
        links.map(|n| (n.attribute("href").unwrap().to_owned(), n.text().unwrap().to_owned())).collect()
    }
}

/// 見本の絵で `count` ページの作品を作り、電子書籍に書き出して読む
fn book(name: &str, toml: &str, count: u32, pages: &[u32], lossless: bool) -> Result<Book, String> {
    let root = std::env::temp_dir().join(format!("komagumi-epub-{name}-{}", std::process::id()));
    let work = Work(root.clone());
    std::fs::create_dir_all(root.join("pages")).unwrap();
    std::fs::create_dir_all(root.join("assets")).unwrap();
    RgbaImage::from_pixel(200, 200, Rgba([200, 30, 40, 255])).save(root.join("assets/cover.png")).unwrap();
    std::fs::write(root.join("komagumi.toml"), format!("schema = 1\n{toml}\n")).unwrap();
    for n in 1..=count {
        let chapter = if n % 2 == 1 { format!("chapter = \"第{n}話 <&>\"\n") } else { String::new() };
        let page = format!(
            "schema = 1\n[layout]\n{chapter}rows = [{{ height = 1, panels = [\"p1\"] }}]\n[[panel]]\nid = \"p1\"\n"
        );
        std::fs::write(root.join(format!("pages/{n:03}.toml")), page).unwrap();
    }
    let project = Project::open(&root).map_err(|e| e.to_string())?;
    let how = Export::new(Kind::Epub { height: 600, lossless }, root.join("out"));
    let done = export(&project, pages, &how, |_| true).map_err(|e| e.to_string())?.unwrap();
    assert_eq!(done.files, [root.join("out/book.epub")]);
    let files = unzip(&std::fs::read(&done.files[0]).unwrap());
    assert_eq!(files[0], ("mimetype".into(), b"application/epub+zip".to_vec()));
    drop(work);

    // 本の情報に書いたものと、入っているものが同じ
    let files: BTreeMap<_, _> = files.into_iter().collect();
    let book = Book { files, notes: done.notes };
    let opf = roxmltree::Document::parse(book.text("item/standard.opf")).unwrap();
    let listed = opf.descendants().filter(|n| n.tag_name().name() == "item").map(|n| n.attribute("href").unwrap());
    let mut listed: Vec<_> = listed.map(|h| format!("item/{h}")).collect();
    listed.extend(["mimetype", "META-INF/container.xml", "item/standard.opf"].map(str::to_owned));
    listed.sort();
    assert_eq!(listed, book.files.keys().cloned().collect::<Vec<_>>());
    // どのページの絵もあり、大きさも書いてあるとおり
    for (name, text) in book.files.iter().filter(|f| f.0.starts_with("item/xhtml/")) {
        let text = std::str::from_utf8(text).unwrap();
        let image = text.split("../image/").nth(1).unwrap().split('"').next().unwrap();
        let image = image::load_from_memory(&book.files[&format!("item/image/{image}")]).unwrap();
        assert_eq!([image.width(), image.height()], [425, 600], "{name}");
        assert!(text.contains("content=\"width=425, height=600\"") && text.contains("viewBox=\"0 0 425 600\""));
    }
    Ok(book)
}

fn names(list: &[(String, String)]) -> Vec<(&str, &str)> {
    list.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect()
}

#[test]
fn the_first_page_is_the_cover_and_the_rest_are_paired() {
    let toml = "title = \"A&B <上>\"\nauthors = [\"原作\", \"作画\"]";
    let book = book("plain", toml, 4, &[1, 2, 3, 4], false).unwrap();
    let expected = [("cover", "center"), ("002", "right"), ("003", "left"), ("004", "right"), ("white", "left")];
    assert_eq!(names(&book.spine()), expected);
    let contents =
        [("xhtml/p-cover.xhtml", "表紙"), ("xhtml/p-cover.xhtml", "第1話 <&>"), ("xhtml/p-003.xhtml", "第3話 <&>")];
    assert_eq!(names(&book.contents()), contents);
    let opf = book.text("item/standard.opf");
    assert!(opf.contains("<dc:title id=\"title\">A&amp;B &lt;上&gt;</dc:title>") && opf.contains("作画</dc:creator>"));
    assert!(opf.contains("href=\"image/cover.jpg\" properties=\"cover-image\"") && opf.contains("\"425x600\""));
    assert!(opf.contains("page-progression-direction=\"rtl\"") && opf.contains("horizontal-rl"));
    assert!(book.notes.is_empty(), "{:?}", book.notes);
}

#[test]
fn a_cover_is_fitted_to_the_page() {
    let toml = "title = \"題\"\nauthors = [\"名\"]\ncover = \"assets/cover.png\"";
    let book = book("cover", toml, 3, &[1, 2, 3], true).unwrap();
    let expected = [("cover", "center"), ("white", "right"), ("001", "left"), ("002", "right"), ("003", "left")];
    assert_eq!(names(&book.spine()), expected);
    let cover = image::load_from_memory(&book.files["item/image/cover.png"]).unwrap().to_rgb8();
    // 切らずに全部見せ、上と下は紙の色
    assert_eq!((cover[(212, 10)].0, cover[(212, 300)].0), ([255; 3], [200, 30, 40]));
    assert_eq!(book.notes.len(), 2, "{:?}", book.notes);
    assert!(book.notes[0].contains("425×600px") && book.notes[1].contains("引き伸ばし"));
}

#[test]
fn sides_follow_the_reading_direction_and_the_first_side() {
    let left = book("ltr", "title = \"題\"\n[page]\ndirection = \"ltr\"", 2, &[1, 2], false).unwrap();
    assert_eq!(names(&left.spine()), [("cover", "center"), ("002", "left"), ("white", "right")]);
    let opf = left.text("item/standard.opf");
    assert!(opf.contains("page-progression-direction=\"ltr\"") && opf.contains("horizontal-lr"));
    // 1と2が向かい合う作品では、1ページ目だけを離さない
    let facing = book("facing", "title = \"題\"\n[page]\nfirst_side = \"right\"", 2, &[1, 2], false).unwrap();
    assert_eq!(names(&facing.spine()), [("001", "right"), ("002", "left")]);
    // 途中だけを書き出すと、表紙はなく、左右はもとのまま
    let part = book("part", "title = \"題\"", 5, &[3, 4], false).unwrap();
    assert_eq!(names(&part.spine()), [("white", "right"), ("003", "left"), ("004", "right"), ("white2", "left")]);
    assert!(
        part.text("item/standard.opf").contains("id=\"i-003\" href=\"image/i-003.jpg\" properties=\"cover-image\"")
    );
    assert!(part.notes[0].contains("authors") && part.notes[1].contains("cover ="), "{:?}", part.notes);
    assert!(book("untitled", "", 1, &[1], false).err().unwrap().contains("title ="));
    assert!(
        book("outside", "title = \"題\"\ncover = \"../a.png\"", 1, &[1], false)
            .err()
            .unwrap()
            .contains("作品フォルダの外")
    );
    let missing = book("missing", "title = \"題\"\ncover = \"assets/x.png\"", 1, &[1], false).err().unwrap();
    assert!(missing.contains("assets/x.png") && missing.contains("cover を直して"), "{missing}");
}

#[test]
fn an_english_book_is_written_in_english() {
    let toml = "title = \"Melon Bread\"\nauthors = [\"Mia\"]\nlanguage = \"en\"\ncover = \"assets/cover.png\"";
    let book = book("english", toml, 2, &[2], false).unwrap();
    assert_eq!(names(&book.contents()), [("xhtml/p-cover.xhtml", "Cover"), ("xhtml/p-002.xhtml", "Story")]);
    let opf = book.text("item/standard.opf");
    assert!(opf.contains("<dc:language>en</dc:language>") && opf.contains("page-progression-direction=\"ltr\""));
    assert!(book.files.values().all(|f| !String::from_utf8_lossy(f).contains("xml:lang=\"ja\"")));
}
