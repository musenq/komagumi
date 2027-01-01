//! 1つの作品を、別の言葉の版としても読む。絵とコマ割りは共通で、セリフとフキダシの違いだけを、原稿の `en` に書く。

use std::sync::Arc;

use serde_json::{Map, Value as Json, json};
use toml_edit::{DocumentMut, Item, TableLike};

use crate::edit::{Edit, error, find};
use crate::manuscript::{
    Balloon, BalloonEdition, Book, BookEdition, FacePart, Language, Page, Shape, Style, StyleEdition, TailTo,
};
use crate::{Error, Project, Result};

/// 英語版のことを書く項目
pub(crate) const KEY: &str = "en";
/// 片方の版だけに出すことを書く項目
const ONLY: &str = "only";

impl Book {
    /// 英語版として開いているなら、その言葉
    pub fn edited(&self) -> Option<Language> {
        self.original.is_some().then_some(self.language)
    }

    /// 英語版を作っている作品か
    pub fn has_edition(&self) -> bool {
        self.en.is_some() || self.original.is_some()
    }

    /// `language` の版の設定。作品と同じ言葉なら、そのまま
    pub fn edition(&self, language: Language) -> Result<Self> {
        if let Some(original) = &self.original {
            return original.edition(language);
        }
        if language == self.language {
            return Ok(self.clone());
        }
        if language != Language::En {
            return Err(error(tr!(
                "作成できるのは日本語作品の英語版のみです。英語作品の日本語版には対応していません",
                "Only an English edition of a Japanese project can be made. A Japanese edition of an English project is not supported"
            )));
        }
        let BookEdition { title, authors, cover, styles } = self.en.clone().unwrap_or_default();
        let style = |(name, style): (&String, &Style)| {
            (name.clone(), translated(style, styles.get(name).cloned().unwrap_or_default()))
        };
        Ok(Self {
            language,
            title: title.unwrap_or_else(|| self.title.clone()),
            authors: authors.unwrap_or_else(|| self.authors.clone()),
            cover: cover.or_else(|| self.cover.clone()),
            styles: self.styles.iter().map(style).collect(),
            original: Some(Arc::new(self.clone())),
            ..self.clone()
        })
    }

    /// フキダシを組むときに使う設定。まだ訳していないものは、もとの言葉のまま組む
    pub fn of(&self, b: &Balloon) -> &Self {
        self.original.as_deref().filter(|_| b.untranslated).unwrap_or(self)
    }
}

impl Balloon {
    /// この版のセリフ。まだ訳していなければ空
    pub fn words(&self) -> &str {
        if self.untranslated { "" } else { &self.text }
    }
}

impl Project {
    /// `language` の版として開き直す
    pub fn edition(&self, language: Language) -> Result<Self> {
        Ok(Self { root: self.root.clone(), book: self.book.edition(language)? })
    }
}

/// 日本語のスタイルから決めた、英語のスタイル。縦書きの20級と、横書きの14級が、同じくらいの大きさに見える
fn translated(style: &Style, own: StyleEdition) -> Style {
    const SCALE: f32 = 0.7;
    const LEAST: f32 = 12.0;
    let usual = if style.font == "gothic" { "bangers" } else { "comic" };
    // 英語の中に残した日本語は、日本語版の書体で出す
    let wide = |part: &Option<FacePart>| {
        let part = part.clone().unwrap_or(FacePart { font: None, scale: 1.0, shift: 0.0 });
        Some(FacePart { font: part.font.or_else(|| Some(style.font.clone())), ..part })
    };
    Style {
        font: own.font.unwrap_or_else(|| usual.into()),
        size: own.size.unwrap_or_else(|| (style.size * SCALE).max(style.size.min(LEAST))),
        line_height: own.line_height.unwrap_or(1.15),
        letter_spacing: own.letter_spacing.unwrap_or(0.0),
        uppercase: own.uppercase.unwrap_or(true),
        emphasis: own.emphasis,
        kanji: wide(&style.kanji),
        kana: wide(&style.kana),
        ..style.clone()
    }
}

/// 英語版として読むときに、フキダシを英語版の値に置き換える
pub(crate) fn translate(page: &mut Page, book: &Book) {
    let Some(language) = book.edited() else { return };
    if let Some(chapter) = page.layout.en.take().and_then(|en| en.chapter) {
        page.layout.chapter = Some(chapter);
    }
    for b in page.balloons.iter_mut().filter(|b| b.only != Some(language)) {
        let en = b.en.clone().unwrap_or_default();
        let BalloonEdition {
            text,
            at,
            size,
            panel,
            shape,
            style,
            tail_to,
            tail_gap,
            connect_to,
            clip,
            font_scale,
            wrap,
            horizontal,
            angle,
        } = en;
        let text = text.filter(|t| !t.trim().is_empty());
        b.untranslated = text.is_none();
        if !b.untranslated {
            // 大きさ、折り返し、組む向きは、日本語のセリフに合わせた値なので使わない
            (b.size, b.wrap, b.written_horizontal) = (None, None, None);
        }
        b.size = size.or(b.size);
        b.wrap = wrap.or(b.wrap);
        b.written_horizontal = horizontal.or(b.written_horizontal);
        b.at = at.unwrap_or(b.at);
        b.panel = panel.unwrap_or_else(|| b.panel.clone());
        b.shape = shape.unwrap_or(b.shape);
        b.style = style.unwrap_or_else(|| b.style.clone());
        b.tail_gap = tail_gap.or(b.tail_gap);
        b.clip = clip.unwrap_or(b.clip);
        b.font_scale = font_scale.unwrap_or(b.font_scale);
        b.angle = angle.unwrap_or(b.angle);
        match tail_to {
            Some(TailTo::Keepout(none)) if none.is_empty() => b.tail_to = None,
            to => b.tail_to = to.or(b.tail_to.take()),
        }
        match connect_to {
            Some(none) if none.is_empty() => b.connect_to = None,
            to => b.connect_to = to.or(b.connect_to.take()),
        }
        b.original = Some(std::mem::replace(&mut b.text, text.unwrap_or_default()));
        if b.untranslated {
            b.text = b.original.clone().unwrap_or_default();
        }
    }
}

/// この版に出さないフキダシを除く
pub(crate) fn hide(page: &mut Page, book: &Book) {
    let all = std::mem::take(&mut page.balloons);
    (page.balloons, page.unseen) = all.into_iter().partition(|b| b.only.is_none_or(|only| only == book.language));
    let unseen = &page.unseen;
    for b in &mut page.balloons {
        b.connect_to = b.connect_to.take().filter(|to| !unseen.iter().any(|u| u.id == *to));
    }
}

/// 英語版を見ながらの編集を、日本語版を変えない編集に直す
pub(crate) fn localized(doc: &DocumentMut, edit: &Edit, language: Language) -> Result<Edit> {
    let shared = |what: &str| {
        Err(error(trf!(
            "{what}は日本語版と共通のため、英語版からは変更できません。edition を外して（エディタでは「日本語」に切り替えて）編集してください。変更は日本語版にも反映されます",
            "Cannot change {what} from the English edition, because it is shared with the Japanese edition. Edit without edition (in the editor, switch to Japanese). The change also applies to the Japanese edition"
        )))
    };
    let code = language.code();
    Ok(match edit {
        Edit::Set { target, values } if target == "layout" => {
            if values.keys().any(|key| key != "chapter") {
                return shared(tr!("コマ割りとページ設定", "the layout or page settings"));
            }
            set(target, [(KEY, Json::Object(values.clone()))])
        }
        Edit::Set { target, values } => {
            let (kind, i) = find(doc, target)?;
            let Some(table) = table(doc, kind, i).filter(|_| kind == "balloon") else {
                return shared(&trf!("コマ「{target}」", "panel \"{target}\""));
            };
            if table.get(ONLY).and_then(Item::as_str) == Some(code) {
                return Ok(edit.clone());
            }
            let (mut own, mut en) = (Map::new(), Map::new());
            for (key, value) in values {
                match key.as_str() {
                    "id" | ONLY => _ = own.insert(key.clone(), value.clone()),
                    KEY => en.extend(value.as_object().cloned().unwrap_or_default()),
                    _ => _ = en.insert(key.clone(), if value.is_null() { unset(table, key) } else { value.clone() }),
                }
            }
            if !en.is_empty() {
                own.insert(KEY.into(), en.into());
            }
            Edit::Set { target: target.clone(), values: own }
        }
        Edit::Add { balloon: Some(b), panel: None, before, after } => {
            let mut b = b.clone();
            // 両方の版のあるフキダシを写したもの。英語版の姿を、そのまま新しいものにする
            if let Some(Json::Object(en)) = b.remove(KEY) {
                if en.contains_key("text") {
                    ["size", "wrap", "horizontal"].iter().for_each(|key| _ = b.remove(*key));
                }
                b.extend(en.into_iter().filter(|(_, v)| !v.is_null()));
                b.retain(|key, v| !(["tail_to", "connect_to"].contains(&key.as_str()) && *v == ""));
            }
            b.insert(ONLY.into(), code.into());
            Edit::Add { balloon: Some(b), panel: None, before: before.clone(), after: after.clone() }
        }
        Edit::Add { .. } => return shared(tr!("コマ", "a panel")),
        Edit::Move { target, .. } | Edit::Remove { target } => {
            let (kind, i) = find(doc, target)?;
            let Some(table) = table(doc, kind, i).filter(|_| kind == "balloon") else {
                return shared(&trf!("コマ「{target}」", "panel \"{target}\""));
            };
            let own = table.get(ONLY).and_then(Item::as_str) == Some(code);
            if own || matches!(edit, Edit::Move { .. }) {
                return Ok(edit.clone());
            }
            // 消すのは英語版からだけ
            set(target, [(ONLY, json!(Language::Ja.code()))])
        }
    })
}

fn set<const N: usize>(target: &str, values: [(&str, Json); N]) -> Edit {
    Edit::Set { target: target.into(), values: values.into_iter().map(|(k, v)| (k.to_owned(), v)).collect() }
}

fn table<'a>(doc: &'a DocumentMut, kind: &str, index: usize) -> Option<&'a dyn TableLike> {
    Some(doc.get(kind)?.as_array_of_tables()?.get(index)? as &dyn TableLike)
}

/// 項目を消したときに書く値。日本語版に書いてあるものは、消すだけでは日本語版の値になるので、ないことを書く
fn unset(shared: &dyn TableLike, key: &str) -> Json {
    if !shared.contains_key(key) {
        return Json::Null;
    }
    match key {
        "tail_to" | "connect_to" => json!(""),
        "shape" => json!(Shape::default().name()),
        "clip" => json!(false),
        "font_scale" => json!(1),
        "angle" => json!(0),
        _ => Json::Null,
    }
}

/// コマやフキダシを消すか名前を変えたときに、見ている版に出ていないものの書き方も合わせる。
/// 見えているものは、編集する側が書き換える
pub(crate) fn follow(doc: &mut DocumentMut, kind: &str, id: &str, new: Option<&str>) {
    let Some(list) = doc.get_mut("balloon").and_then(Item::as_array_of_tables_mut) else { return };
    let (at, key) = if kind == "panel" { ("panel", "panel") } else { ("connect_to", "connect_to") };
    let own = |t: &toml_edit::Table| t.get(ONLY).and_then(Item::as_str) == Some(Language::En.code());
    let points = |t: &dyn TableLike, key: &str| t.get(key).and_then(Item::as_str) == Some(id);
    if kind == "panel" && new.is_none() {
        list.retain(|t| !(own(t) && points(t, at)));
    }
    let change = |t: &mut dyn TableLike, key: &str| match new {
        Some(new) => {
            if let Some(value) = t.get_mut(key) {
                let decor = value.as_value().map(|v| v.decor().clone());
                *value = toml_edit::value(new);
                if let (Some(value), Some(decor)) = (value.as_value_mut(), decor) {
                    *value.decor_mut() = decor;
                }
            }
        }
        None => _ = t.remove(key),
    };
    for t in list.iter_mut() {
        if own(t) && points(t, at) {
            change(t, at);
        }
        if let Some(en) = t.get_mut(KEY).and_then(Item::as_table_like_mut)
            && points(en, key)
        {
            change(en, key);
        }
    }
}

/// 編集で、もう片方の版が読めなくなっていないか確かめる
pub(crate) fn check_other(project: &Project, number: u32, source: &str, edited: &str) -> Result<()> {
    if !(edited.contains(KEY) || edited.contains(ONLY)) {
        return Ok(());
    }
    let (other, name) = match project.book.edited() {
        Some(_) => (Language::Ja, tr!("日本語版", "Japanese edition")),
        None if project.book.language == Language::Ja => (Language::En, tr!("英語版", "English edition")),
        None => return Ok(()),
    };
    let other = project.edition(other)?;
    match other.parse_page(number, edited) {
        // もともと読めないなら、この編集のせいではない
        Err(e) if other.parse_page(number, source).is_ok() => {
            let message = if let Error::Invalid { message, .. } = &e { message.clone() } else { e.to_string() };
            Err(error(trf!(
                "編集すると{name}が読めなくなります: {message}",
                "After this edit, the {name} can no longer be read: {message}"
            )))
        }
        _ => Ok(()),
    }
}
