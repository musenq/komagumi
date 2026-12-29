//! 画像を覚えておいて描いても、毎回読み直したときと同じ絵になるか。

use std::fs;
use std::path::Path;

use komagumi_core::compose::Guides;
use komagumi_core::{Project, arrange, compose};
use komagumi_render::{Area, Cache, Options, render, render_with};

#[test]
fn cached_pictures_are_the_same() {
    let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/sample");
    let root = std::env::temp_dir().join(format!("komagumi-cache-{}", std::process::id()));
    fs::create_dir_all(root.join("assets")).unwrap();
    for entry in fs::read_dir(sample.join("assets")).unwrap() {
        let path = entry.unwrap().path();
        fs::copy(&path, root.join("assets").join(path.file_name().unwrap())).unwrap();
    }
    let project = Project { root: root.clone(), ..Project::open(&sample).unwrap() };
    let page = Project::open(&sample).unwrap().page(1).unwrap();
    let mut cache = Cache::default();
    let mut last = Vec::new();
    let mut check = |page: &komagumi_core::Page, dpi: f32, changed: bool| {
        let scene = compose::scene(arrange(&project, page).unwrap(), Guides::default()).unwrap();
        let options = Options { dpi, area: Area::Trim };
        let drawn = render_with(&mut cache, &scene, options).unwrap().rgb;
        assert!(drawn == render(&scene, options).unwrap().rgb);
        assert_eq!(drawn != last, changed);
        last = drawn;
    };
    check(&page, 50.0, true);
    check(&page, 50.0, false);
    check(&page, 40.0, true);
    let mut moved = page.clone();
    for (zoom, focus, flip) in [(1.7, [0.5, 0.5], false), (1.7, [0.3, 0.6], false), (1.7, [0.3, 0.6], true)] {
        (moved.panels[0].zoom, moved.panels[0].focus, moved.panels[0].flip) = (zoom, focus, flip);
        check(&moved, 40.0, true);
    }
    // 画像のファイルを差し替えたら、描き直す
    let [a, b] = [0, 1].map(|i| root.join(page.panels[i].image.as_ref().unwrap()));
    fs::copy(&b, &a).unwrap();
    check(&moved, 40.0, true);
    fs::remove_dir_all(&root).unwrap();
}
