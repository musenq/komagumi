//! 見本ページを描き、基準画像と比べる。
//! 見た目を意図して変えたときは `UPDATE_GOLDEN=1 cargo test` で基準画像を更新する。

use std::path::Path;

use komagumi_core::{Project, compose};
use komagumi_render::{Options, render};

#[test]
fn sample_page_matches_the_golden_image() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let project = Project::open(here.join("../../examples/sample")).unwrap();
    let scene = compose(&project, &project.page(1).unwrap()).unwrap();
    assert!(scene.warnings.is_empty(), "{:?}", scene.warnings);
    let page = render(&scene, Options { dpi: 72.0, bleed: true }).unwrap();

    let golden = here.join("tests/golden/sample.png");
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        page.save_png(&golden).unwrap();
    }
    let expected = image::open(&golden).unwrap().into_rgb8();
    assert_eq!((page.width, page.height), expected.dimensions());
    // CPUごとの丸めの差だけを許す
    let far = page.rgb.iter().zip(expected.as_raw()).filter(|(a, b)| a.abs_diff(**b) > 8).count();
    assert!(far * 10_000 < page.rgb.len(), "{far} 個の値が基準画像と違います");
}
