//! 1枚の絵を、見開きの2ページに続けて描く。

use std::path::PathBuf;

use komagumi_core::adjust::Sheet;
use komagumi_core::compose::{Arrangement, arrange_beside};
use komagumi_core::diagnostic::{Diagnostic, Rule};
use komagumi_core::edit::{apply, apply_to_page};
use komagumi_core::show::show;
use komagumi_core::{Project, arrange};

struct Work(PathBuf);

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 絵のある右のページ（2）と、続きの左のページ（3）
const RIGHT: &str = r#"schema = 1
[layout]
rows = [{ height = 2, panels = ["a"], slant = 10 }, { height = 1, panels = ["b"] }]
[[panel]]
id = "a"
image = "wide.png"
bleed = ["top", "right"]
keepout = [{ label = "顔", rect = [0.1, 0.3, 0.1, 0.1] }, { label = "手", rect = [0.8, 0.3, 0.1, 0.1] }]
[[panel]]
id = "b"
"#;
const LEFT: &str = r#"schema = 1
[layout]
rows = [{ height = 1, panels = ["c"] }, { height = 1, panels = ["d", "e"] }]
[[panel]]
id = "c"
image = "old.png"
zoom = 1.5
[[panel]]
id = "d"
[[panel]]
id = "e"
"#;

fn work(name: &str) -> Work {
    let root = std::env::temp_dir().join(format!("komagumi-spread-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("pages")).unwrap();
    let write = |name: &str, body: &str| std::fs::write(root.join(name), body).unwrap();
    write("komagumi.toml", "schema = 1\n");
    write("pages/001.toml", "schema = 1\n");
    write("pages/002.toml", RIGHT);
    write("pages/003.toml", LEFT);
    image::RgbImage::new(4000, 1900).save(root.join("wide.png")).unwrap();
    image::RgbImage::new(2400, 2400).save(root.join("old.png")).unwrap();
    Work(root)
}

impl Work {
    fn project(&self) -> Project {
        Project::open(&self.0).unwrap()
    }

    fn write(&self, page: u32, source: &str) {
        std::fs::write(self.0.join(format!("pages/{page:03}.toml")), source).unwrap();
    }

    fn arrange(&self, page: u32) -> Arrangement {
        let project = self.project();
        arrange(&project, &project.page(page).unwrap()).unwrap()
    }

    fn sheet(&self, page: u32) -> Sheet {
        let project = self.project();
        let (source, written) = (project.page_source(page).unwrap(), project.page(page).unwrap());
        Sheet::new(&arrange(&project, &written).unwrap(), &written, &project.book.page, &source)
    }

    /// 2ページの `a` の続きを、3ページに描く
    fn join(&self) -> String {
        let (id, edits) = self.sheet(3).join(&self.sheet(2), "a").unwrap();
        self.write(3, &apply(LEFT, &edits).unwrap());
        id
    }
}

fn rules(found: &[Diagnostic]) -> Vec<Rule> {
    found.iter().map(|d| d.rule).collect()
}

#[test]
fn one_picture_runs_across_both_pages() {
    let work = work("joined");
    assert!(work.sheet(2).can_join("a") && !work.sheet(2).can_join("b"));
    assert_eq!(work.join(), "c");
    let (right, left) = (work.arrange(2), work.arrange(3));
    assert_eq!((rules(&right.diagnostics), rules(&left.diagnostics)), (vec![], vec![]), "{:?}", left.diagnostics);
    let (a, c) = (right.panel("a").unwrap(), left.panel("c").unwrap());
    // 同じ絵を同じ大きさで、谷間をはさんでちょうど続く
    let (one, other) = (&a.image.as_ref().unwrap(), &c.image.as_ref().unwrap());
    assert_eq!((&one.0, one.1.scale), (&other.0, other.1.scale));
    let fold = [one.1.to_image([0.0, 80.0]), other.1.to_image([182.0, 80.0])];
    assert!((fold[0][0] - fold[1][0]).abs() < 1e-3 && (fold[0][1] - fold[1][1]).abs() < 1e-3, "{fold:?}");
    // 谷間の向こうへ、塗り足しのぶんまで延びる。コマの中の位置の基準は変わらない
    assert!(a.shape.clip.bounds()[0] < -3.0 && c.shape.clip.bounds()[2] > 185.0);
    assert_eq!(a.shape.frame.bounds()[0], 13.0);
    // 余白の外の断ち切りも、向かいとそろう
    assert!(c.shape.clip.bounds()[0] < -3.0 && c.shape.clip.bounds()[1] < -3.0);
    // 顔の位置は、どちらのページからも使える
    assert_eq!((a.keepout.len(), c.keepout.len()), (2, 2));
    assert!(a.keepout[1].1[0] > 91.0 && c.keepout[0].1[2] < 91.0);

    let project = work.project();
    let seen = |page: u32| show(&project, page, &project.page_source(page).unwrap()).unwrap();
    assert_eq!((seen(2).facing, seen(1).facing), (Some(3), None));
    let (owner, follower) = (seen(2), seen(3));
    let joined = |v: &komagumi_core::show::PanelView| {
        let j = v.joined.as_ref().unwrap();
        (j.page, j.panel.clone(), j.continues)
    };
    assert_eq!(joined(&owner.panels[0]), (3, "c".into(), false));
    assert_eq!(joined(&follower.panels[0]), (2, "a".into(), true));
    assert_eq!(follower.panels[0].image.as_ref().unwrap().path, "wide.png");
    // 2つのページの見えている範囲を合わせると、コマを合わせた範囲になる
    let [l, r] = [&follower, &owner].map(|v| v.panels[0].image.as_ref().unwrap().visible);
    assert!((l[2] - r[0]).abs() < 0.01 && l[0] < 0.05 && r[2] > 0.95, "{l:?} {r:?}");
}

#[test]
fn the_picture_is_moved_from_the_page_that_has_it() {
    let work = work("moved");
    work.join();
    let (right, left) = (work.sheet(2), work.sheet(3));
    assert!(right.zoom_of("a").is_some() && left.zoom_of("c").is_none());
    assert!(!left.can_join("c") && !right.can_join("a"));
    let zoomed = apply(RIGHT, &[right.zoom("a", 1.5).unwrap()]).unwrap();
    // 保存する前の向かいのページに合わせても描ける
    let project = work.project();
    let (page, other) = (project.page(3).unwrap(), project.parse_page(2, &zoomed).unwrap());
    let ahead = arrange_beside(&project, &page, Some(&other)).unwrap();
    work.write(2, &zoomed);
    let fit = |a: &Arrangement| a.panel("c").unwrap().image.as_ref().unwrap().1;
    assert_eq!(fit(&ahead), fit(&work.arrange(3)));
    assert_ne!(fit(&ahead).scale, left.joint("c").map(|_| 0.0).unwrap());
    // 続きのコマのフキダシも、向かいに書いた顔を指せる
    let talk = "[[balloon]]\nid = \"b1\"\npanel = \"c\"\nat = [0.7, 0.2]\ntail_to = \"顔\"\ntext = \"あ\"\n";
    let source = work.project().page_source(3).unwrap();
    work.write(3, &format!("{source}{talk}"));
    assert_eq!(work.sheet(3).speakers("b1").0, ["顔", "手"]);
    assert!(work.arrange(3).balloons[0].tip.is_some());
    work.write(3, &format!("{source}{}", talk.replace("顔", "足")));
    let found = work.arrange(3).diagnostics;
    assert!(found.iter().any(|d| d.rule == Rule::TailTarget && d.message.contains("顔, 手")), "{found:?}");
}

#[test]
fn what_cannot_be_joined_is_explained_and_can_be_undone() {
    let work = work("broken");
    work.join();
    let good = work.project().page_source(3).unwrap();
    for (page, from, to, expected) in [
        (3, "continues = \"a\"", "continues = \"z\"", "「z」が見つかりません（画像のあるコマ: a）"),
        (3, "continues = \"a\"", "continues = \"b\"", "「b」に画像が設定されていません"),
        (3, "panels = [\"c\"]", "panels = [\"d\", \"c\"]", "のど側（右端）に接していない"),
    ] {
        let mut source = good.replace(from, to);
        if to.contains("\"d\"") {
            source = source.replace("panels = [\"d\", \"e\"]", "panels = [\"e\"]");
        }
        work.write(page, &source);
        let found = work.arrange(3).diagnostics;
        let broken = found.iter().find(|d| d.rule == Rule::SpreadBroken).unwrap_or_else(|| panic!("{found:?}"));
        assert!(broken.message.contains(expected), "{}", broken.message);
        // もとのページには、知らせない
        assert!(!rules(&work.arrange(2).diagnostics).contains(&Rule::SpreadBroken));
        let fixed = apply_to_page(&work.project(), 3, &source, &broken.fixes[..1]).unwrap();
        work.write(3, &fixed);
        assert!(rules(&work.arrange(3).diagnostics).is_empty());
    }
    // 1人で置くページと、向かいのないページ
    work.write(1, &good);
    assert!(work.arrange(1).diagnostics[0].message.contains("向かい合うページがない"));
    work.write(3, &good);
    std::fs::remove_file(work.0.join("pages/002.toml")).unwrap();
    assert!(work.arrange(3).diagnostics[0].message.contains("向かいの2ページが存在しない"));
    // 絵のことは、向かいのページにだけ書ける
    let twice = good.replace("continues = \"a\"", "continues = \"a\"\nzoom = 2");
    assert!(work.project().parse_page(3, &twice).unwrap_err().to_string().contains("zoom を書けません"));
}

#[test]
fn steps_and_faces_at_the_fold_are_noticed() {
    let work = work("steps");
    work.join();
    let good = work.project().page_source(3).unwrap();
    work.write(3, &good.replace("[layout]", "[layout]\ntop = 20").replace("bleed", "# bleed"));
    let found = work.arrange(3).diagnostics;
    assert!(rules(&found).contains(&Rule::SpreadStep) && found[0].message.contains("上の辺が"), "{found:?}");
    work.write(3, &good);
    let printed = |source: &str| {
        work.write(2, source);
        rules(&work.arrange(2).for_print)
    };
    assert!(!printed(RIGHT).contains(&Rule::KeepoutFold));
    assert!(!printed(RIGHT).contains(&Rule::BleedBinding));
    let crossing = RIGHT.replace("[0.8, 0.3, 0.1, 0.1]", "[0.45, 0.3, 0.1, 0.1]");
    assert!(printed(&crossing).contains(&Rule::KeepoutFold));
    // 谷間をまたいでも、切れたことにはならない
    assert!(rules(&work.arrange(2).diagnostics).is_empty());
}
