//! 1冊の電子書籍（EPUB 3）にする。ページは絵にして、固定レイアウトで並べる。
//!
//! 形は、電書連（デジタル出版者連盟）の「EPUB 3 制作ガイド」1.1.4 の、固定レイアウト型のひな形に合わせる。
//! 表紙のほかは、左右のページが必ず対になる。Kindleだけが見る項目も入れる。

use komagumi_core::{tr, trf};
use std::fmt::Write as _;
use std::time::{SystemTime, UNIX_EPOCH};

use image::{Rgb, RgbImage, RgbaImage, imageops};
use komagumi_core::Project;
use komagumi_core::figure::load;
use komagumi_core::manuscript::{Direction, Language, Side};
use komagumi_core::scene::Color;
use sha2::{Digest, Sha256};

use crate::{Error, Format, Rendered};

/// 絵のファイルの形式。Kindleでは、JPEGのほかは使えない
fn format(lossless: bool) -> Format {
    if lossless { Format::Png } else { Format::Jpeg }
}

/// 1枚の絵だけのページ
struct Leaf {
    /// `cover`、`001`、`white` など。ファイルの名前に使う
    name: String,
    /// 絵のファイルの名前。白いページどうしは、同じ絵を使う
    image: String,
    /// 置く側。表紙は中央に置くので、ない
    side: Option<Side>,
}

/// 目次に出す所
struct Entry {
    title: String,
    leaf: String,
}

/// EPUBを組み立てる。ページを1つずつ渡すので、全ページの絵を別に持たなくてよい
pub struct Epub {
    title: String,
    authors: Vec<String>,
    language: Language,
    rtl: bool,
    /// 1ページ目を置く側
    first_side: Side,
    background: Color,
    format: Format,
    /// 絵の大きさ（px）。全部のページで同じ
    size: Option<[u32; 2]>,
    zip: Zip,
    leaves: Vec<Leaf>,
    /// 絵のファイルの名前
    images: Vec<String>,
    entries: Vec<Entry>,
    /// 次のページを置く側
    next: Side,
    /// 白いページの数
    whites: usize,
    /// 表紙にする絵
    cover: Option<RgbaImage>,
    notes: Vec<String>,
}

/// 本の中に出る、決まった言葉
struct Names {
    cover: &'static str,
    body: &'static str,
    contents: &'static str,
    summary: &'static str,
}

fn names(language: Language) -> Names {
    // 訳さない：本の中身なので、作品の言葉で決まる
    match language {
        Language::Ja => Names {
            cover: "表紙",
            body: "本文",
            contents: "目次",
            summary: "各ページが画像で構成された固定レイアウトのマンガです。代替テキストは含まれていません。",
        },
        Language::En => Names {
            cover: "Cover",
            body: "Story",
            contents: "Contents",
            summary: "A comic whose pages are images. No text alternatives are included.",
        },
    }
}

impl Epub {
    pub fn new(project: &Project, lossless: bool) -> Result<Self, Error> {
        let book = &project.book;
        let title = book.title.trim().to_owned();
        if title.is_empty() {
            let hint = tr!(
                "作品名が設定されていません。komagumi.toml に title = \"作品名\" を記述してください",
                "The project has no title. Write title = \"Title\" in komagumi.toml"
            );
            return Err(Error::Epub(hint.into()));
        }
        let authors: Vec<_> = book.authors.iter().map(|a| a.trim().to_owned()).filter(|a| !a.is_empty()).collect();
        let mut notes = vec![];
        if authors.is_empty() {
            notes.push(
                tr!(
                    "作者名が設定されていません。komagumi.toml に authors = [\"作者名\"] を記述すると電子書籍のメタデータに反映されます",
                    "No author is set. Write authors = [\"Name\"] in komagumi.toml to add it to the metadata of the e-book"
                ).into(),
            );
        }
        let cover = book.cover.as_ref().map(|path| {
            load(&project.root.join(path)).map_err(|e| {
                let path = path.display();
                Error::Epub(trf!(
                    "表紙画像 {path} を読み込めません（{e}）。komagumi.toml の cover を確認してください",
                    "Cannot load the cover image {path} ({e}). Check cover in komagumi.toml"
                ))
            })
        });
        let cover = cover.transpose()?;
        let rtl = book.page.direction == Direction::Rtl;
        let mut zip = Zip::default();
        // 先頭に、圧縮しないで入れる決まり
        zip.add("mimetype", b"application/epub+zip")?;
        zip.add("META-INF/container.xml", CONTAINER.as_bytes())?;
        zip.add("item/style/fixed-layout-jp.css", STYLE.as_bytes())?;
        Ok(Self {
            title,
            authors,
            language: book.language,
            rtl,
            first_side: book.page.first_side(),
            background: book.page.background_color,
            format: format(lossless),
            size: None,
            zip,
            leaves: vec![],
            images: vec![],
            entries: vec![],
            next: start(rtl),
            whites: 0,
            cover,
            notes,
        })
    }

    /// ページを足す。`chapter` は、ここから始まる話の名前
    pub fn add_page(&mut self, page: u32, image: &Rendered, chapter: Option<&str>) -> Result<(), Error> {
        let first = self.size.is_none();
        self.size = Some([image.width, image.height]);
        if let Some(cover) = self.cover.take() {
            let cover = self.fit_cover(&cover, [image.width, image.height]);
            self.put("cover", None, &cover)?;
        }
        let side = self.first_side.of(page);
        // 見開きの片方だけになる1ページ目は、表紙として1枚で見せる
        let covers = first && self.leaves.is_empty() && page == 1 && side != start(self.rtl);
        let name = if covers { "cover".into() } else { format!("{page:03}") };
        if covers {
            self.put(&name, None, image)?;
        } else {
            if side != self.next {
                self.blank()?;
            }
            self.put(&name, Some(side), image)?;
        }
        if first && self.leaves[0].name != "cover" {
            self.notes.push(trf!(
                "表紙画像が未設定のため、{page}ページをサムネイルに使用しました。表紙を設定するには komagumi.toml に cover = \"assets/cover.png\" などを記述してください",
                "No cover image is set, so page {page} was used for the thumbnail. To set a cover, write a line such as cover = \"assets/cover.png\" in komagumi.toml"
            ));
        }
        if let Some(title) = chapter.map(str::trim).filter(|t| !t.is_empty()) {
            self.entries.push(Entry { title: title.into(), leaf: name });
        }
        Ok(())
    }

    /// 組み立て終えたファイルの中身と、知らせること
    pub fn finish(mut self) -> Result<(Vec<u8>, Vec<String>), Error> {
        let Some(size) = self.size else {
            return Err(Error::Epub(tr!("ページがありません", "There are no pages").into()));
        };
        if self.next != start(self.rtl) {
            self.blank()?;
        }
        for leaf in &self.leaves {
            self.zip.add(&format!("item/xhtml/p-{}.xhtml", leaf.name), self.page(leaf, size).as_bytes())?;
        }
        self.zip.add("item/navigation-documents.xhtml", self.navigation().as_bytes())?;
        self.zip.add("item/standard.opf", self.package(size, &now()).as_bytes())?;
        Ok((self.zip.finish()?, self.notes))
    }

    /// 絵と、それを見せるページを足す
    fn put(&mut self, name: &str, side: Option<Side>, image: &Rendered) -> Result<(), Error> {
        let file = if side.is_none() { name.into() } else { format!("i-{name}") };
        self.image(&file, image)?;
        self.turn(name.into(), file, side);
        Ok(())
    }

    fn turn(&mut self, name: String, image: String, side: Option<Side>) {
        if let Some(side) = side {
            self.next = other(side);
        }
        self.leaves.push(Leaf { name, image, side });
    }

    fn image(&mut self, name: &str, image: &Rendered) -> Result<(), Error> {
        let data = image.encode(self.format)?;
        self.zip.add(&format!("item/image/{name}.{}", self.format.extension()), &data)?;
        self.images.push(name.into());
        Ok(())
    }

    /// 左右を対にするための、何もないページ
    fn blank(&mut self) -> Result<(), Error> {
        const WHITE: &str = "i-white";
        if self.whites == 0 {
            let [width, height] = self.size.unwrap_or([1, 1]);
            let rgb = self.background.0.repeat((width * height) as usize);
            self.image(WHITE, &Rendered { width, height, dpi: 72.0, rgb })?;
        }
        self.whites += 1;
        // 同じページを2度並べると、正しく動かないアプリがある
        let name = if self.whites == 1 { "white".into() } else { format!("white{}", self.whites) };
        self.turn(name, WHITE.into(), Some(self.next));
        Ok(())
    }

    /// 表紙の絵を、ページと同じ大きさにする。切らずに全部見せ、余った所は紙の色にする
    fn fit_cover(&mut self, cover: &RgbaImage, [width, height]: [u32; 2]) -> Rendered {
        let paper = self.background.0;
        // 透けた所には、紙の色が見える
        let flat = RgbImage::from_fn(cover.width(), cover.height(), |x, y| {
            let [r, g, b, a] = cover[(x, y)].0;
            let mix = |c: u8, under: u8| {
                ((u32::from(c) * u32::from(a) + u32::from(under) * (255 - u32::from(a))) / 255) as u8
            };
            Rgb([mix(r, paper[0]), mix(g, paper[1]), mix(b, paper[2])])
        });
        let [w, h] = [flat.width(), flat.height()].map(|v| v.max(1) as f32);
        let scale = (width as f32 / w).min(height as f32 / h);
        let [inner_w, inner_h] = [(w, width), (h, height)].map(|(v, most)| ((v * scale).round() as u32).clamp(1, most));
        // 1%までの違いは、見ても分からない
        if inner_w * 100 < width * 99 || inner_h * 100 < height * 99 {
            self.notes.push(trf!(
                "表紙画像の縦横比がページと異なるため、端に余白を追加しました。{width}×{height}px の画像なら余白なしで収まります",
                "The cover image has different proportions from the pages, so blank space was added at the edges. An image of {width} x {height} px fits without it"
            ));
        }
        if scale > 1.1 {
            self.notes.push(trf!(
                "表紙画像が小さいため拡大しました。{width}×{height}px 以上の画像に差し替えてください",
                "The cover image is small and was enlarged. Replace it with one of at least {width} x {height} px"
            ));
        }
        let small = imageops::resize(&flat, inner_w, inner_h, imageops::FilterType::Lanczos3);
        let mut whole = RgbImage::from_pixel(width, height, Rgb(paper));
        imageops::replace(&mut whole, &small, i64::from((width - inner_w) / 2), i64::from((height - inner_h) / 2));
        Rendered { width, height, dpi: 72.0, rgb: whole.into_raw() }
    }

    fn page(&self, leaf: &Leaf, [w, h]: [u32; 2]) -> String {
        let language = self.language.code();
        let (title, image, extension) = (escape(&self.title), &leaf.image, self.format.extension());
        let body = if leaf.side.is_none() { "<body epub:type=\"cover\">" } else { "<body>" };
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE html>
<html
 xmlns="http://www.w3.org/1999/xhtml"
 xmlns:epub="http://www.idpf.org/2007/ops"
 xml:lang="{language}"
>
<head>
<meta charset="UTF-8"/>
<title>{title}</title>
<link rel="stylesheet" type="text/css" href="../style/fixed-layout-jp.css"/>
<meta name="viewport" content="width={w}, height={h}"/>
</head>
{body}
<div class="main">

<svg xmlns="http://www.w3.org/2000/svg" version="1.1"
 xmlns:xlink="http://www.w3.org/1999/xlink"
 width="100%" height="100%" viewBox="0 0 {w} {h}">
<image width="{w}" height="{h}" xlink:href="../image/{image}.{extension}"/>
</svg>

</div>
</body>
</html>
"#
        )
    }

    /// 目次
    fn navigation(&self) -> String {
        let (language, names) = (self.language.code(), names(self.language));
        let contents = names.contents;
        let mut list = String::new();
        let mut line = |leaf: &str, title: &str| {
            _ = writeln!(list, "<li><a href=\"xhtml/p-{leaf}.xhtml\">{}</a></li>", escape(title));
        };
        let covered = self.leaves.iter().any(|l| l.side.is_none());
        if covered {
            line("cover", names.cover);
        }
        self.entries.iter().for_each(|e| line(&e.leaf, &e.title));
        let body =
            self.leaves.iter().find(|l| l.side.is_some() && l.image == format!("i-{}", l.name) && l.name != "white");
        if let Some(body) = body.filter(|_| self.entries.is_empty()) {
            line(&body.name, names.body);
        }
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE html>
<html
 xmlns="http://www.w3.org/1999/xhtml"
 xmlns:epub="http://www.idpf.org/2007/ops"
 xml:lang="{language}"
>
<head>
<meta charset="UTF-8"/>
<title>{contents}</title>
</head>
<body>
<nav epub:type="toc" id="toc">
<h1>{contents}</h1>
<ol>
{list}</ol>
</nav>
</body>
</html>
"#
        )
    }

    /// 本の情報と、ページの並び
    fn package(&self, [w, h]: [u32; 2], modified: &str) -> String {
        let (language, summary) = (self.language.code(), names(self.language).summary);
        let (title, id) = (escape(&self.title), identifier(&self.title, &self.authors));
        let mut authors = String::new();
        for (i, name) in self.authors.iter().enumerate() {
            let id = format!("creator{:02}", i + 1);
            _ = writeln!(authors, "<dc:creator id=\"{id}\">{}</dc:creator>", escape(name));
            _ = writeln!(authors, "<meta refines=\"#{id}\" property=\"role\" scheme=\"marc:relators\">aut</meta>");
        }
        // 本棚に出る絵。表紙がなければ、最初のページ
        let shelf = self.leaves.iter().map(|l| &l.image).find(|i| *i != "i-white").map_or("", String::as_str);
        let (kind, extension) = match self.format {
            Format::Png => ("image/png", "png"),
            _ => ("image/jpeg", "jpg"),
        };
        let (mut items, mut spine) = (String::new(), String::new());
        for image in &self.images {
            let cover = if image == shelf { " properties=\"cover-image\"" } else { "" };
            _ = writeln!(
                items,
                "<item media-type=\"{kind}\" id=\"{image}\" href=\"image/{image}.{extension}\"{cover}/>"
            );
        }
        for Leaf { name, side, .. } in &self.leaves {
            let kind = "application/xhtml+xml";
            _ = writeln!(
                items,
                "<item media-type=\"{kind}\" id=\"p-{name}\" href=\"xhtml/p-{name}.xhtml\" properties=\"svg\"/>"
            );
            let place = match side {
                None => "rendition:page-spread-center",
                Some(Side::Left) => "page-spread-left",
                Some(Side::Right) => "page-spread-right",
            };
            _ = writeln!(spine, "<itemref linear=\"yes\" idref=\"p-{name}\" properties=\"{place}\"/>");
        }
        let (direction, writing) = if self.rtl { ("rtl", "horizontal-rl") } else { ("ltr", "horizontal-lr") };
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<package
 xmlns="http://www.idpf.org/2007/opf"
 version="3.0"
 xml:lang="{language}"
 unique-identifier="unique-id"
 prefix="rendition: http://www.idpf.org/vocab/rendition/#
         ebpaj: http://www.ebpaj.jp/
         dpfj: https://www.dpfj.or.jp/
         fixed-layout-jp: http://www.digital-comic.jp/"
>

<metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
<dc:title id="title">{title}</dc:title>
{authors}<dc:language>{language}</dc:language>
<dc:identifier id="unique-id">urn:uuid:{id}</dc:identifier>
<meta property="dcterms:modified">{modified}</meta>

<!-- Fixed layout -->
<meta property="rendition:layout">pre-paginated</meta>
<meta property="rendition:spread">landscape</meta>
<meta property="fixed-layout-jp:viewport">width={w}, height={h}</meta>
<meta property="ebpaj:guide-version">1.1.4</meta>
<meta property="dpfj:guide-version">1.1.4</meta>

<!-- Kindle -->
<meta name="cover" content="{shelf}"/>
<meta name="fixed-layout" content="true"/>
<meta name="original-resolution" content="{w}x{h}"/>
<meta name="book-type" content="comic"/>
<meta name="primary-writing-mode" content="{writing}"/>

<!-- Accessibility: the dialogue is part of the images -->
<meta property="schema:accessMode">visual</meta>
<meta property="schema:accessModeSufficient">visual</meta>
<meta property="schema:accessibilityFeature">tableOfContents</meta>
<meta property="schema:accessibilityHazard">none</meta>
<meta property="schema:accessibilitySummary">{summary}</meta>
</metadata>

<manifest>
<item media-type="application/xhtml+xml" id="toc" href="navigation-documents.xhtml" properties="nav"/>
<item media-type="text/css" id="fixed-layout-jp" href="style/fixed-layout-jp.css"/>
{items}</manifest>

<spine page-progression-direction="{direction}">
{spine}</spine>

</package>
"#
        )
    }
}

/// 見開きで、先に読む側
fn start(rtl: bool) -> Side {
    if rtl { Side::Right } else { Side::Left }
}

fn other(side: Side) -> Side {
    match side {
        Side::Left => Side::Right,
        Side::Right => Side::Left,
    }
}

const CONTAINER: &str = r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
<rootfiles>
<rootfile full-path="item/standard.opf" media-type="application/oebps-package+xml"/>
</rootfiles>
</container>
"#;

const STYLE: &str = r#"@charset "UTF-8";

html,
body {
  margin:    0;
  padding:   0;
  font-size: 0;
}
svg {
  margin:    0;
  padding:   0;
}
"#;

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // XMLに書けない文字
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// 本の番号（UUID）。作品名と作者が同じなら、書き出し直しても同じになるので、読むアプリが同じ本とみなす
fn identifier(title: &str, authors: &[String]) -> String {
    let hash = Sha256::digest(format!("komagumi\n{title}\n{}", authors.join("\n")));
    let mut id: [u8; 16] = std::array::from_fn(|i| hash[i]);
    // 決まった計算で作ったことを表す、第8版
    id[6] = id[6] & 0x0f | 0x80;
    id[8] = id[8] & 0x3f | 0x80;
    let hex: String = id.iter().map(|b| format!("{b:02x}")).collect();
    [&hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]].join("-")
}

fn now() -> String {
    time(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()))
}

/// 1970年からの秒数を、`2027-01-01T00:00:00Z` の形にする
fn time(seconds: u64) -> String {
    let (mut days, rest) = (seconds / 86400, seconds % 86400);
    let leap = |year: u64| year.is_multiple_of(4) && !year.is_multiple_of(100) || year.is_multiple_of(400);
    let mut year = 1970;
    while days >= 365 + u64::from(leap(year)) {
        days -= 365 + u64::from(leap(year));
        year += 1;
    }
    let mut month = 1;
    for length in [31, 28 + u64::from(leap(year)), 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
        if days < length {
            break;
        }
        days -= length;
        month += 1;
    }
    format!("{year:04}-{month:02}-{:02}T{:02}:{:02}:{:02}Z", days + 1, rest / 3600, rest / 60 % 60, rest % 60)
}

/// 圧縮しないzip。中身のほとんどは、もう縮めてある絵
#[derive(Default)]
struct Zip {
    data: Vec<u8>,
    /// 最後に置く、ファイルの一覧
    index: Vec<u8>,
    count: u16,
}

impl Zip {
    fn add(&mut self, name: &str, content: &[u8]) -> Result<(), Error> {
        let too_large = || {
            Error::Epub(
                tr!(
                    "ファイルサイズが上限（4GB）を超えています。画像の解像度を下げるか分冊してください",
                    "The file is over the size limit (4 GB). Lower the image resolution or split the book"
                )
                .into(),
            )
        };
        let at = u32::try_from(self.data.len()).map_err(|_| too_large())?;
        let size = u32::try_from(content.len()).map_err(|_| too_large())?;
        self.count = self.count.checked_add(1).ok_or_else(too_large)?;
        // 必要な版、印（名前はUTF-8）、圧縮なし、時刻（1980年1月1日）、検査の値、大きさ2つ、名前の長さ、付け足しなし
        let mut about = vec![];
        about.extend([10u16, 0x0800, 0, 0, 0x0021].iter().flat_map(|v| v.to_le_bytes()));
        about.extend([crc32fast::hash(content), size, size].iter().flat_map(|v| v.to_le_bytes()));
        about.extend([name.len() as u16, 0].iter().flat_map(|v| v.to_le_bytes()));
        self.data.extend(b"PK\x03\x04");
        self.data.extend(&about);
        self.data.extend(name.as_bytes());
        self.data.extend(content);
        self.index.extend(b"PK\x01\x02\x0a\x00");
        self.index.extend(&about);
        // 説明なし、1つ目のファイル、種類と属性なし
        self.index.extend([0; 10]);
        self.index.extend(at.to_le_bytes());
        self.index.extend(name.as_bytes());
        Ok(())
    }

    fn finish(mut self) -> Result<Vec<u8>, Error> {
        let at = u32::try_from(self.data.len())
            .map_err(|_| Error::Epub(tr!("大きすぎます（上限は4GB）", "It is too large (the limit is 4 GB)").into()))?;
        let size = self.index.len() as u32;
        self.data.extend(&self.index);
        self.data.extend(b"PK\x05\x06\0\0\0\0");
        self.data.extend([self.count; 2].iter().flat_map(|v| v.to_le_bytes()));
        self.data.extend([size, at].iter().flat_map(|v| v.to_le_bytes()));
        self.data.extend([0; 2]);
        Ok(self.data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_written_in_utc() {
        assert_eq!(time(0), "1970-01-01T00:00:00Z");
        assert_eq!(time(951_782_399), "2000-02-28T23:59:59Z");
        assert_eq!(time(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(time(1_798_761_600), "2027-01-01T00:00:00Z");
    }

    #[test]
    fn the_same_work_keeps_its_number() {
        let id = identifier("題名", &["作者".into()]);
        assert_eq!(id, identifier("題名", &["作者".into()]));
        assert_ne!(id, identifier("題名 2", &["作者".into()]));
        assert_eq!((id.len(), &id[14..15]), (36, "8"));
    }
}
