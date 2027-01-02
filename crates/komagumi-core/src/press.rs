//! 印刷所に出すために、絵の外へ足すもの。トンボ、隠しノンブル、とじる側を除いた塗り足し。

use crate::compose::{Arrangement, Guides, arrange, hidden_number, scene};
use crate::manuscript::{Edge, Page, Project};
use crate::overlay::rectangle;
use crate::scene::{Color, Item, Part, Scene, Segment};
use crate::{Error, Result};

/// 印刷用に足すもの
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Press {
    /// トンボ
    pub marks: bool,
    /// 番号の見えないページに、隠しノンブルを入れる
    pub numbers: bool,
    /// とじる側には、塗り足しを付けない
    pub open_spine: bool,
    /// 塗り足しの幅（mm）を、作品の設定から変える
    pub bleed: Option<f32>,
}

/// トンボの線の長さ（mm）
const LENGTH: f32 = 10.0;
/// トンボの外に空ける幅（mm）
const ROOM: f32 = 2.0;
/// 線の太さ（mm）。断裁の位置がぶれないよう、細くする
const LINE: f32 = 0.1;
/// 中央のトンボで、塗り足しから横線までの間
const CROSS: f32 = 4.0;

/// `compose` と同じシーンに、印刷用のものを足す
pub fn compose_for(project: &Project, page: &Page, press: Press) -> Result<Scene> {
    compose_with(project, page, press, Guides::default())
}

/// 確認用の表示も重ねる
pub fn compose_with(project: &Project, page: &Page, press: Press, guides: Guides) -> Result<Scene> {
    let mut project = std::borrow::Cow::Borrowed(project);
    if let Some(bleed) = press.bleed {
        project.to_mut().book.page.bleed = bleed;
    }
    let mut a = arrange(&project, page)?;
    if press.numbers && a.number.is_none() {
        a.number = hidden_number(&project, page.number, &mut a)?;
    }
    let spine = a.spine;
    let mut scene = scene(a, guides)?;
    if press.open_spine {
        match spine {
            Some(Edge::Left) => scene.edges[0] = 0.0,
            Some(Edge::Right) => scene.edges[2] = 0.0,
            _ => {
                return Err(Error::Edit(
                    tr!(
                        "のど（綴じ側）が特定できないため、塗り足しを設定できません",
                        "Cannot configure bleed area because the spine side cannot be determined"
                    )
                    .into(),
                ));
            }
        }
    }
    if press.marks {
        add_marks(&mut scene);
    }
    Ok(scene)
}

/// 塗り足しの外を白くして、角と中央にトンボを引く
fn add_marks(scene: &mut Scene) {
    let ([w, h], b) = (scene.size, scene.bleed);
    let far = b + LENGTH + ROOM;
    let white = [
        [-far, -far, w + far, -b],
        [-far, h + b, w + far, h + far],
        [-far, -b, -b, h + b],
        [w + b, -b, w + far, h + b],
    ];
    scene.items.push(Item::plain(Part::Marks, white.map(rectangle).to_vec(), Color::WHITE));

    let line = |points: &[[f32; 2]]| -> Vec<Segment> {
        let first = points.iter().take(1).map(|p| Segment::Move(*p));
        first.chain(points[1..].iter().map(|p| Segment::Line(*p))).collect()
    };
    let end = b + LENGTH;
    let mut paths = vec![];
    // 角ごとに、仕上がりの線から塗り足しの線へ折れる鉤を2つ
    for (x, out_x) in [(0.0, -1.0), (w, 1.0)] {
        for (y, out_y) in [(0.0, -1.0), (h, 1.0)] {
            let (bx, by, ex, ey) = (x + out_x * b, y + out_y * b, x + out_x * end, y + out_y * end);
            paths.push(line(&[[x, ey], [x, by], [ex, by]]));
            paths.push(line(&[[ex, y], [bx, y], [bx, ey]]));
        }
    }
    // 辺の中央に、十字
    for (y, out) in [(-b, -1.0), (h + b, 1.0)] {
        paths.push(line(&[[w / 2.0, y], [w / 2.0, y + out * LENGTH]]));
        paths.push(line(&[[w / 2.0 - LENGTH, y + out * CROSS], [w / 2.0 + LENGTH, y + out * CROSS]]));
    }
    for (x, out) in [(-b, -1.0), (w + b, 1.0)] {
        paths.push(line(&[[x, h / 2.0], [x + out * LENGTH, h / 2.0]]));
        paths.push(line(&[[x + out * CROSS, h / 2.0 - LENGTH], [x + out * CROSS, h / 2.0 + LENGTH]]));
    }
    scene.items.push(Item::Shapes {
        part: Part::Marks,
        paths,
        stroke: Some((LINE, Color::BLACK)),
        fill: None,
        opacity: 1.0,
        shadow: None,
        clip: None,
    });
    scene.edges = [far; 4];
}

/// 文字と大事な絵を入れておく範囲 [左, 上, 右, 下]（mm）
///
/// 印刷所の案内では、断裁のずれを見込んで仕上がりから3〜5mm以上、とじる側は10mmほど内側
pub(crate) fn safe_area(a: &Arrangement) -> [f32; 4] {
    const EDGE: f32 = 5.0;
    const SPINE: f32 = 10.0;
    let side = |edge| if a.spine == Some(edge) { SPINE } else { EDGE };
    [side(Edge::Left), EDGE, a.size[0] - side(Edge::Right), a.size[1] - EDGE]
}
