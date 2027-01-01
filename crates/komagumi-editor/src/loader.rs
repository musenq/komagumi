//! 作品を読んで描く。ファイルが変わったら、変わったページだけを読み直す。ここでは作品に何も書かない。

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, BTreeSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use komagumi_core::activity::{self, Activity};
use komagumi_core::adjust::Sheet;
use komagumi_core::compose::{self, Arrangement, Guides};
use komagumi_core::diagnostic::Rule;
use komagumi_core::edit::{self, Edit};
use komagumi_core::history::{self, Neighbors, Target};
use komagumi_core::lock::LOCK_FILE;
use komagumi_core::manuscript::{BOOK_FILE, Direction};
use komagumi_core::scene::{Item, Part};
use komagumi_core::{Diagnostic, Page, Project, Result, Scene, arrange};
use komagumi_render::{Area, Cache, Options, Rendered, print, render, render_with};

use crate::setting::Setting;

/// 一覧に並べる小さい絵の解像度
const THUMB_DPI: f32 = 60.0;

/// 画面に知らせること
pub enum Update {
    Book(Box<Book>),
    Page(Box<PageView>),
    Picture(Picture),
    /// 見ているページの、戻せる編集とやり直せる編集
    History(u32, Neighbors),
    /// ページの並びの、戻せる変更とやり直せる変更
    Order(Neighbors),
    /// 作品全体の設定の、戻せる変更とやり直せる変更
    Setting(Neighbors),
    /// AIがしている操作。終わってしばらくすると `None`
    Activity(Option<Activity>),
}

/// 書きかけのセリフや、動かしている途中のもの。保存する前に、絵で確かめるために使う
#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
    pub page: u32,
    pub edits: Vec<Edit>,
}

impl Draft {
    /// 変えるもののID
    fn targets(&self) -> impl Iterator<Item = &str> {
        self.edits
            .iter()
            .flat_map(|e| match e {
                // 名前を変えたときは、新しい名前も
                Edit::Set { target, values } => [Some(target.as_str()), values.get("id").and_then(|id| id.as_str())],
                Edit::Move { target, .. } | Edit::Remove { target } => [Some(target.as_str()), None],
                Edit::Add { panel, balloon, .. } => {
                    [panel.iter().chain(balloon).find_map(|m| m.get("id")?.as_str()), None]
                }
            })
            .flatten()
    }
}

/// 作品全体。`komagumi.toml` かページの並びが変わるたびに届く
pub struct Book {
    pub title: String,
    pub rtl: bool,
    pub pages: Vec<u32>,
    /// 書体スタイルの名前
    pub styles: Vec<String>,
    /// 今の `komagumi.toml`。読めないときはない
    pub setting: Option<Setting>,
    /// `komagumi.toml` を読めない理由。このときページは前のまま
    pub error: Option<String>,
}

pub struct PageView {
    pub number: u32,
    /// 読む前に受け取っていた、最後の頼みの番号
    pub seen: u64,
    /// 読んだ原稿の版。ファイルを読めないときは空
    pub version: String,
    /// 絵と置いたもの。原稿を読めないときはない
    pub drawn: Option<Drawn>,
    pub diagnostics: Vec<Diagnostic>,
}

pub struct Drawn {
    /// 仕上がりの大きさ（mm）
    pub size: [f32; 2],
    /// 書きかけの間は、大きい絵だけを描く
    pub thumb: Option<Rendered>,
    /// 見ているページなら、大きい絵も一緒に渡す。絵と印がずれて見えないようにするため
    pub picture: Option<Picture>,
    /// 下から描く順
    pub marks: Vec<Mark>,
    /// 絵のとおりの配置
    pub sheet: Sheet,
    /// ファイルにあるとおりの原稿
    pub page: Page,
    /// 前に読んだときから変わったもの。初めて読んだときは空。この画面で書いたものは入れない
    pub changes: Vec<Change>,
}

pub struct Picture {
    pub page: u32,
    pub image: Rendered,
}

/// 置いたコマかフキダシ
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    /// 検査結果の対象と同じ名前。コマは `p1`、フキダシは `p1/b1`
    pub target: String,
    /// ページ上のmmで [左, 上, 右, 下]
    pub rect: [f32; 4],
    /// ファイルにあるセリフ。フキダシだけにある
    pub text: Option<String>,
    /// 見た目が変わると変わる値
    look: u64,
}

impl Mark {
    /// フキダシなら、そのID
    pub fn balloon(&self) -> Option<&str> {
        self.target.split_once('/').map(|(_, id)| id)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub target: String,
    /// 消えたものは、前にあった場所
    pub rect: [f32; 4],
    pub kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Added,
    Changed,
    Removed,
}

/// 1ページについて覚えておくこと
#[derive(Default)]
struct Known {
    stamp: u64,
    /// 原稿のほかに、絵に関わるファイル
    files: Vec<PathBuf>,
    /// 最後に読めたときに置いたもの
    marks: Option<Vec<Mark>>,
    /// この画面で変えたもののID。コマ割りは `layout`
    own: BTreeSet<String>,
}

pub struct Loader {
    root: PathBuf,
    project: Option<Project>,
    book_stamp: Option<u64>,
    known: BTreeMap<u32, Known>,
    /// 読み直すページ
    dirty: BTreeSet<u32>,
    /// 見ているページと、必要な解像度
    view: Option<(u32, f32)>,
    /// 大きい絵に重ねる、確認用の表示
    guides: Guides,
    /// 印刷するときだけの注意も出すか
    printing: bool,
    /// 大きい絵を描き直すか
    redraw: bool,
    draft: Option<Draft>,
    /// 見ているページの画像。動かしている間に、すぐ描き直せるようにする
    cache: Cache,
    neighbors: Option<(u32, Neighbors)>,
    order: Neighbors,
    setting: Neighbors,
    activity: Option<Activity>,
    /// 最後に受け取った頼みの番号
    pub seen: u64,
}

impl Loader {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            project: None,
            book_stamp: None,
            known: BTreeMap::new(),
            dirty: BTreeSet::new(),
            view: None,
            guides: Guides::default(),
            printing: false,
            redraw: false,
            draft: None,
            cache: Cache::default(),
            neighbors: None,
            order: Neighbors::default(),
            setting: Neighbors::default(),
            activity: None,
            seen: 0,
        }
    }

    /// 変わっていなくても、このページを読み直す
    pub fn reread(&mut self, page: u32) {
        if self.known.contains_key(&page) {
            self.dirty.insert(page);
        }
    }

    /// 全部のページを、初めて読むときと同じように読み直す。この画面でページの並びを変えたとき、
    /// 番号の変わったページを「変わった場所」として強調しないため
    pub fn restart(&mut self) {
        self.known.clear();
        self.dirty.clear();
        self.book_stamp = None;
        self.neighbors = None;
        self.draft = None;
    }

    /// まだ保存していない変更を絵に入れる。`None` で、ファイルのとおりに戻す
    pub fn set_draft(&mut self, draft: Option<Draft>) {
        if self.draft == draft {
            return;
        }
        for d in [&self.draft, &draft].into_iter().flatten() {
            if let Some(known) = self.known.get_mut(&d.page) {
                known.own.extend(d.targets().map(str::to_owned));
                self.dirty.insert(d.page);
            }
        }
        self.draft = draft;
    }

    pub fn look_at(&mut self, page: u32, dpi: f32, guides: Guides) {
        self.redraw |= self.view != Some((page, dpi)) || self.guides != guides;
        self.view = Some((page, dpi));
        self.guides = guides;
    }

    pub fn set_printing(&mut self, printing: bool) {
        if std::mem::replace(&mut self.printing, printing) != printing {
            self.dirty.extend(self.known.keys());
        }
    }

    /// ファイルの変化を調べる。ページは `step` で読み直す
    pub fn scan(&mut self) -> Vec<Update> {
        let stamp = book_stamp(&self.root);
        let changed = self.book_stamp.replace(stamp) != Some(stamp);
        let mut updates: Vec<_> = changed.then(|| Update::Book(Box::new(self.open()))).into_iter().collect();
        if let Some(project) = &self.project {
            for (n, known) in &self.known {
                if known.stamp != page_stamp(project, project.page_source(*n).ok().as_deref(), &known.files) {
                    self.dirty.insert(*n);
                }
            }
        }
        if let Some((page, _)) = self.view.filter(|v| self.known.contains_key(&v.0)) {
            let found = Some((page, history::neighbors(&self.root, Target::Page(page))));
            if self.neighbors != found {
                self.neighbors.clone_from(&found);
                updates.extend(found.map(|(page, n)| Update::History(page, n)));
            }
        }
        let order = history::neighbors(&self.root, Target::Pages);
        if self.order != order {
            self.order.clone_from(&order);
            updates.push(Update::Order(order));
        }
        let setting = history::neighbors(&self.root, Target::Book);
        if self.setting != setting {
            self.setting.clone_from(&setting);
            updates.push(Update::Setting(setting));
        }
        let activity = activity::current(&self.root);
        if self.activity != activity {
            self.activity.clone_from(&activity);
            updates.push(Update::Activity(activity));
        }
        updates
    }

    fn open(&mut self) -> Book {
        let opened = Project::open(&self.root).and_then(|p| p.page_numbers().map(|n| (p, n)));
        let error = match opened {
            Ok((project, numbers)) => {
                // ページ数の注意は最後のページに出すので、最後だったページも調べ直す
                if self.printing && self.known.len() != numbers.len() {
                    self.dirty.extend(self.known.keys().last().into_iter().chain(numbers.last()));
                }
                self.known.retain(|n, _| numbers.contains(n));
                self.dirty.retain(|n| numbers.contains(n));
                for n in numbers {
                    self.known.entry(n).or_insert_with(|| {
                        self.dirty.insert(n);
                        Known::default()
                    });
                }
                self.project = Some(project);
                None
            }
            Err(e) => Some(e.to_string()),
        };
        let setup = self.project.as_ref().map(|p| &p.book);
        Book {
            title: setup.map(|b| b.title.clone()).unwrap_or_default(),
            rtl: setup.is_none_or(|b| b.page.direction == Direction::Rtl),
            pages: self.known.keys().copied().collect(),
            styles: setup.map(|b| b.styles.keys().cloned().collect()).unwrap_or_default(),
            setting: if error.is_none() { Setting::read(&self.root).ok() } else { None },
            error,
        }
    }

    /// 残っている仕事を1つ進める。見ているページを先にする
    pub fn step(&mut self) -> Option<Update> {
        let project = self.project.as_ref()?;
        let viewed = self.view.filter(|(n, _)| self.known.contains_key(n));
        let next = viewed.map(|v| v.0).filter(|n| self.dirty.contains(n));
        if next.is_none()
            && let Some((page, dpi)) = viewed
            && std::mem::take(&mut self.redraw)
        {
            // 読めない原稿は、ページを読んだときに知らせてある
            let source = project.page_source(page).ok()?;
            let scene =
                compose::scene(place(project, page, &source, self.draft.as_ref()).ok()?.arrangement, self.guides)
                    .ok()?;
            let image = render_with(&mut self.cache, &scene, Options { dpi, area: Area::Trim }).ok()?;
            return Some(Update::Picture(Picture { page, image }));
        }
        let number = next.or_else(|| self.dirty.first().copied())?;
        self.dirty.remove(&number);
        let dpi = viewed.filter(|v| v.0 == number).map(|v| v.1);
        let known = self.known.get_mut(&number)?;
        let draft = self.draft.as_ref().filter(|d| d.page == number);
        let view = dpi.map(|dpi| (dpi, self.guides, &mut self.cache));
        let mut page = load(project, number, known, view, draft, self.printing);
        page.seen = self.seen;
        if dpi.is_some() {
            self.redraw = false;
        }
        Some(Update::Page(Box::new(page)))
    }

    pub fn busy(&self) -> bool {
        let redraw = self.redraw && self.view.is_some_and(|(n, _)| self.known.contains_key(&n));
        self.project.is_some() && (redraw || !self.dirty.is_empty())
    }
}

struct Placed {
    arrangement: Arrangement,
    sheet: Sheet,
    /// ファイルにあるとおりの原稿
    page: Page,
}

fn place(project: &Project, number: u32, source: &str, draft: Option<&Draft>) -> Result<Placed> {
    let page = project.parse_page(number, source)?;
    let setup = &project.book.page;
    let drafted = draft.filter(|d| d.page == number).and_then(|d| {
        let edited = edit::apply(source, &d.edits).ok()?;
        // 書きかけで読めなくなるときは、ファイルのとおりに描く
        let page = project.parse_page(number, &edited).ok()?;
        let arrangement = arrange(project, &page).ok()?;
        Some((Sheet::new(&arrangement, &page, setup, &edited), arrangement))
    });
    let (sheet, arrangement) = match drafted {
        Some(found) => found,
        None => {
            let arrangement = arrange(project, &page)?;
            (Sheet::new(&arrangement, &page, setup, source), arrangement)
        }
    };
    Ok(Placed { arrangement, sheet, page })
}

/// 見ているページの、大きい絵の解像度、重ねる表示、画像の覚え
type View<'a> = (f32, Guides, &'a mut Cache);

/// `view` は、見ているページのときだけ
fn load(
    project: &Project,
    number: u32,
    known: &mut Known,
    view: Option<View>,
    draft: Option<&Draft>,
    printing: bool,
) -> PageView {
    let source = project.page_source(number);
    if let Ok(page) = source.as_ref().map_err(drop).and_then(|s| project.parse_page(number, s).map_err(drop)) {
        let images = page.panels.iter().flat_map(|p| p.image.iter().chain(p.cutout.iter().map(|c| &c.image)));
        known.files = images.map(|i| project.root.join(i)).collect();
    }
    // 描いている間に変わったファイルは、次に調べたときに気づけるよう、描く前の値を覚える
    known.stamp = page_stamp(project, source.as_deref().ok(), &known.files);

    let version = source.as_deref().map(edit::version).unwrap_or_default();
    let read = |drawn, diagnostics| PageView { number, seen: 0, version, drawn, diagnostics };
    let Placed { arrangement: placed, sheet, page } = match source.and_then(|s| place(project, number, &s, draft)) {
        Ok(found) => found,
        Err(e) => return read(None, vec![Diagnostic::unreadable(&e)]),
    };
    let marks = marks(&placed, &page);
    let mut changes = known.marks.as_ref().map(|old| compare(old, &marks)).unwrap_or_default();
    // コマを変えると、中のフキダシも動く
    let own = |c: &Change| known.own.contains("layout") || c.target.split('/').any(|id| known.own.contains(id));
    changes.retain(|c| !own(c));
    known.own.retain(|id| draft.is_some_and(|d| d.targets().any(|t| t == id)));
    let guides = view.as_ref().map(|v| v.1).unwrap_or_default();
    let mut scene = match compose::scene(placed, guides) {
        Ok(scene) => scene,
        Err(e) => return read(None, vec![Diagnostic::unreadable(&e)]),
    };
    if printing {
        print::check(&mut scene);
    }
    let mut diagnostics = std::mem::take(&mut scene.diagnostics);
    match draw(&mut scene, number, view, draft.is_none()) {
        Ok((thumb, picture)) => {
            known.marks = Some(marks.clone());
            read(Some(Drawn { size: scene.size, thumb, picture, marks, sheet, page, changes }), diagnostics)
        }
        Err(e) => {
            let hint = "画像を開けるか確かめて、書き出し直してください";
            diagnostics.insert(0, Diagnostic::new(Rule::ImageUnreadable, "page", e.to_string(), hint));
            read(None, diagnostics)
        }
    }
}

type Drawing = (Option<Rendered>, Option<Picture>);

fn draw(
    scene: &mut Scene,
    page: u32,
    view: Option<View>,
    thumb: bool,
) -> std::result::Result<Drawing, komagumi_render::Error> {
    let area = Area::Trim;
    let small = Options { dpi: THUMB_DPI, area };
    let Some((dpi, _, cache)) = view else {
        return Ok((thumb.then(|| render(scene, small)).transpose()?, None));
    };
    let image = render_with(cache, scene, Options { dpi, area })?;
    // 一覧の小さい絵には、確認用の表示を入れない
    let guide = |i: &Item| matches!(i, Item::Shapes { part: Part::Guide, .. } | Item::Glyphs { part: Part::Guide, .. });
    scene.items.retain(|i| !guide(i));
    let thumb = thumb.then(|| render_with(cache, scene, small)).transpose()?;
    Ok((thumb, Some(Picture { page, image })))
}

fn marks(a: &Arrangement, page: &Page) -> Vec<Mark> {
    let panels = a.panels.iter().map(|p| {
        let image = p.image.as_ref().map(|(path, fit)| (file_stamp(path), *fit));
        let cutout = p.cutout.as_ref().map(|c| (file_stamp(&c.path), c.fit, &c.clip, c.pick));
        Mark {
            target: p.id.clone(),
            rect: p.shape.clip.bounds(),
            text: None,
            look: hash(&format!("{:?}", (&p.shape.clip, p.border, image, cutout))),
        }
    });
    let balloons = a.balloons.iter().map(|b| {
        let glyphs: Vec<_> =
            b.text.glyphs.iter().map(|g| (&a.fonts.list[g.font].name, g.id, g.origin, g.matrix)).collect();
        Mark {
            target: b.target(),
            rect: b.rect(),
            text: page.balloons.iter().find(|p| p.id == b.id).map(|p| p.text.clone()),
            look: hash(&format!(
                "{:?}",
                (b.form, b.center, b.radius, b.tip, &b.connect_to, &b.ink, b.skin, &b.clip, glyphs)
            )),
        }
    });
    panels.chain(balloons).collect()
}

fn compare(old: &[Mark], new: &[Mark]) -> Vec<Change> {
    let find = |marks: &[Mark], target: &str| marks.iter().position(|m| m.target == target);
    let change = |m: &Mark, kind| Change { target: m.target.clone(), rect: m.rect, kind };
    let removed = old.iter().filter(|m| find(new, &m.target).is_none()).map(|m| change(m, Kind::Removed));
    let rest = new.iter().filter_map(|m| match find(old, &m.target) {
        None => Some(change(m, Kind::Added)),
        Some(i) => (old[i].look != m.look).then(|| change(m, Kind::Changed)),
    });
    rest.chain(removed).collect()
}

fn hash(value: &impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// 中身を読まずに、書き換えられたかを見分ける
fn file_stamp(path: &Path) -> Option<(u64, std::time::SystemTime)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()?))
}

/// `komagumi.toml` かページの並びが変わると変わる値
fn book_stamp(root: &Path) -> u64 {
    let mut names: Vec<_> =
        std::fs::read_dir(root.join("pages")).into_iter().flatten().filter_map(|e| Some(e.ok()?.file_name())).collect();
    names.sort_unstable();
    hash(&(std::fs::read(root.join(BOOK_FILE)).ok(), names))
}

/// ページの絵に関わるものが変わると変わる値
fn page_stamp(project: &Project, source: Option<&str>, files: &[PathBuf]) -> u64 {
    let styles = project.book.styles.values();
    let fonts = styles.flat_map(|s| {
        let parts = [&s.kanji, &s.kana].into_iter().flatten().filter_map(|p| p.font.as_ref());
        std::iter::once(&s.font).chain(parts)
    });
    let fonts: Vec<_> = fonts.map(|f| file_stamp(&project.root.join(f))).collect();
    let files: Vec<_> = files.iter().map(|f| file_stamp(f)).collect();
    let lock = std::fs::read(project.root.join(LOCK_FILE)).ok();
    hash(&(source, lock, fonts, files, format!("{:?}", project.book)))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::testing::{PAGE, Work};

    /// 変化を調べ、仕事がなくなるまで進める
    fn settle(loader: &mut Loader) -> (Option<Book>, Vec<PageView>, Vec<Picture>) {
        let (mut book, mut pages, mut pictures) = (None, vec![], vec![]);
        let mut take = |u| match u {
            Update::Book(b) => book = Some(*b),
            Update::Page(p) => pages.push(*p),
            Update::Picture(p) => pictures.push(p),
            Update::History(..) | Update::Order(_) | Update::Setting(_) | Update::Activity(_) => {}
        };
        loader.scan().into_iter().for_each(&mut take);
        while loader.busy() {
            if let Some(u) = loader.step() {
                take(u);
            }
        }
        (book, pages, pictures)
    }

    fn changes(page: &PageView) -> Vec<(&str, Kind)> {
        page.drawn.as_ref().unwrap().changes.iter().map(|c| (c.target.as_str(), c.kind)).collect()
    }

    #[test]
    fn viewed_page_comes_first() {
        let work = Work::new("first");
        let mut loader = Loader::new(work.0.clone());
        loader.look_at(2, 60.0, Guides::default());
        let (book, pages, pictures) = settle(&mut loader);
        let book = book.unwrap();
        assert_eq!((book.title.as_str(), book.pages.as_slice(), book.error), ("試し", &[1, 2][..], None));
        assert_eq!(pages.iter().map(|p| p.number).collect::<Vec<_>>(), [2, 1]);
        // 見ているページの大きい絵は、ページと一緒に届く
        assert!(pages[0].drawn.as_ref().unwrap().picture.is_some());
        assert!(pages[1].drawn.as_ref().unwrap().picture.is_none());
        assert!(pictures.is_empty());
        assert!(changes(&pages[0]).is_empty());
        // 何も変わらなければ、何もしない
        let (book, pages, _) = settle(&mut loader);
        assert!(book.is_none() && pages.is_empty());
    }

    #[test]
    fn only_the_changed_page_is_read_again() {
        let work = Work::new("changed");
        let mut loader = Loader::new(work.0.clone());
        settle(&mut loader);
        let added = "[[balloon]]\nid = \"b3\"\npanel = \"p2\"\nat = [0.2, 0.2]\ntext = \"や\"\n";
        let edited = PAGE.replace("おはよう", "おやすみ").replace("id = \"b2\"", "id = \"b9\"") + added;
        work.write("pages/001.toml", &edited);
        let (book, pages, _) = settle(&mut loader);
        assert!(book.is_none());
        assert_eq!(pages.len(), 1);
        let expected =
            [("p1/b1", Kind::Changed), ("p2/b9", Kind::Added), ("p2/b3", Kind::Added), ("p2/b2", Kind::Removed)];
        assert_eq!(changes(&pages[0]), expected);
        // 見た目が変わらない書き換えは、変わった場所にしない
        work.write("pages/001.toml", &format!("# メモ\n{edited}"));
        assert!(changes(&settle(&mut loader).1[0]).is_empty());
    }

    #[test]
    fn broken_page_is_compared_with_the_last_good_one() {
        let work = Work::new("broken");
        let mut loader = Loader::new(work.0.clone());
        settle(&mut loader);
        work.write("pages/002.toml", "schema = ");
        let pages = settle(&mut loader).1;
        assert!(pages[0].drawn.is_none());
        assert_eq!(pages[0].diagnostics[0].rule, Rule::InvalidManuscript);
        work.write("pages/002.toml", &PAGE.replace("こんにちは", "こんばんは"));
        assert_eq!(changes(&settle(&mut loader).1[0]), [("p2/b2", Kind::Changed)]);
    }

    #[test]
    fn book_and_page_list_are_followed() {
        let work = Work::new("book");
        let mut loader = Loader::new(work.0.clone());
        settle(&mut loader);
        // 書き間違いの間は、前のページを残す
        work.write(BOOK_FILE, "schema = 1\ntitle = ");
        let (book, pages, _) = settle(&mut loader);
        let book = book.unwrap();
        assert!(book.error.is_some() && book.pages == [1, 2] && pages.is_empty());
        // 書体を変えると、全部のページが変わる
        work.write(BOOK_FILE, "schema = 1\ntitle = \"試し\"\n[styles.normal]\nfont = \"gothic\"\nsize = 20\n");
        let (book, pages, _) = settle(&mut loader);
        assert!(book.unwrap().error.is_none());
        assert_eq!(changes(&pages[0]), [("p1/b1", Kind::Changed), ("p2/b2", Kind::Changed)]);
        assert_eq!(pages.len(), 2);

        fs::remove_file(work.0.join("pages/001.toml")).unwrap();
        work.write("pages/003.toml", PAGE);
        let (book, pages, _) = settle(&mut loader);
        assert_eq!(book.unwrap().pages, [2, 3]);
        assert_eq!(pages.iter().map(|p| p.number).collect::<Vec<_>>(), [3]);
    }

    #[test]
    fn picture_that_appears_later_is_noticed() {
        let work = Work::new("image");
        let source = PAGE.replacen("id = \"p1\"", "id = \"p1\"\nimage = \"cut.png\"", 1);
        work.write("pages/001.toml", &source);
        let mut loader = Loader::new(work.0.clone());
        let pages = settle(&mut loader).1;
        assert_eq!(pages[0].diagnostics[0].rule, Rule::ImageUnreadable);
        let gray = Rendered { width: 30, height: 40, dpi: 72.0, rgb: vec![128; 30 * 40 * 3] };
        gray.save_png(&work.0.join("cut.png")).unwrap();
        let pages = settle(&mut loader).1;
        assert_eq!(changes(&pages[0]), [("p1", Kind::Changed)]);
        assert!(pages[0].diagnostics.iter().all(|d| d.rule != Rule::ImageUnreadable));
    }

    #[test]
    fn draft_is_drawn_but_not_reported_as_a_change() {
        let work = Work::new("draft");
        let mut loader = Loader::new(work.0.clone());
        loader.look_at(1, 60.0, Guides::default());
        let before = settle(&mut loader).1.remove(0).drawn.unwrap();
        let draft = |text: &str| {
            let values = [("text".to_owned(), text.into())].into_iter().collect();
            Some(Draft { page: 1, edits: vec![Edit::Set { target: "b1".into(), values }] })
        };
        loader.set_draft(draft("おはよう\nございます"));
        let pages = settle(&mut loader).1;
        assert_eq!(pages.len(), 1);
        let after = pages[0].drawn.as_ref().unwrap();
        assert_ne!(after.picture.as_ref().unwrap().image.rgb, before.picture.unwrap().image.rgb);
        assert!(after.thumb.is_none() && after.changes.is_empty());
        // セリフは、ファイルにあるとおりに渡す
        let text = |d: &Drawn| d.marks.iter().find(|m| m.target == "p1/b1").unwrap().text.clone().unwrap();
        assert_eq!(text(after), "おはよう");
        // 書いている間に、ほかの場所がファイルで変わったら知らせる
        work.write("pages/001.toml", &PAGE.replace("こんにちは", "こんばんは"));
        assert_eq!(changes(&settle(&mut loader).1[0]), [("p2/b2", Kind::Changed)]);
        // やめると元の絵に戻り、変わった場所にはしない
        loader.set_draft(None);
        let pages = settle(&mut loader).1;
        assert!(changes(&pages[0]).is_empty() && pages[0].drawn.as_ref().unwrap().thumb.is_some());
        // そのあとでファイルが変わったら、ふだんどおりに知らせる
        work.write("pages/001.toml", &PAGE.replace("おはよう", "やあ").replace("こんにちは", "こんばんは"));
        assert_eq!(changes(&settle(&mut loader).1[0]), [("p1/b1", Kind::Changed)]);
    }

    #[test]
    fn nothing_is_written() {
        let work = Work::new("readonly");
        let mut loader = Loader::new(work.0.clone());
        loader.look_at(1, 60.0, Guides::default());
        settle(&mut loader);
        let mut names: Vec<_> = fs::read_dir(&work.0).unwrap().map(|e| e.unwrap().file_name()).collect();
        names.sort();
        assert_eq!(names, [BOOK_FILE, "pages"]);
    }

    #[test]
    fn folder_without_a_work() {
        let mut loader = Loader::new(std::env::temp_dir().join("komagumi-editor-none"));
        let (book, pages, _) = settle(&mut loader);
        assert!(book.unwrap().error.unwrap().contains("komagumi.toml") && pages.is_empty());
    }
}
