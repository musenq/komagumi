//! フォントの読み込みと、文字がある・ないの判定。

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use sha2::{Digest, Sha256};
use skrifa::instance::{LocationRef, Size};
use skrifa::{FontRef, MetadataProvider};

use crate::{Error, Result};

const ANTIQUE: &[u8] = include_bytes!("../fonts/ShipporiAntique-Regular.ttf");
const GOTHIC: &[u8] = include_bytes!("../fonts/ZenKakuGothicNew-Black.ttf");

pub struct Font {
    pub name: String,
    pub data: Arc<[u8]>,
    pub(crate) shaper: harfrust::Font,
    pub units_per_em: f32,
    /// 大文字の高さ（文字の大きさに対する割合）
    pub cap_height: f32,
    hash: OnceLock<String>,
}

impl Font {
    fn new(name: &str, data: Arc<[u8]>) -> std::result::Result<Self, String> {
        let face = FontRef::from_index(&data, 0).map_err(|e| e.to_string())?;
        let m = face.metrics(Size::unscaled(), LocationRef::default());
        let units_per_em = f32::from(m.units_per_em);
        let cap_height = m.cap_height.filter(|c| *c > 0.0).unwrap_or(units_per_em * 0.73) / units_per_em;
        let shaper = harfrust::Font::new(data.to_vec(), 0).ok_or("フォントとして読めません")?;
        Ok(Self { name: name.into(), data, shaper, units_per_em, cap_height, hash: OnceLock::new() })
    }

    /// 中身のSHA-256（16進）。フォントが入れ替わったことに気づくために使う
    pub fn hash(&self) -> &str {
        self.hash.get_or_init(|| hex(&Sha256::digest(&self.data)))
    }

    pub fn has(&self, c: char) -> bool {
        FontRef::from_index(&self.data, 0).is_ok_and(|f| f.charmap().map(c).is_some())
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// 内蔵の書体の名前か
pub fn is_builtin(spec: &str) -> bool {
    ["antique", "gothic"].contains(&spec)
}

/// 使うフォントの一覧。同じ指定は1度だけ読む
#[derive(Default)]
pub struct Fonts {
    pub list: Vec<Font>,
    index: BTreeMap<String, usize>,
}

impl Fonts {
    pub fn load(&mut self, spec: &str, root: &Path) -> Result<usize> {
        if let Some(i) = self.index.get(spec) {
            return Ok(*i);
        }
        let path = root.join(spec);
        let data: Arc<[u8]> = match spec {
            "antique" => ANTIQUE.into(),
            "gothic" => GOTHIC.into(),
            _ => std::fs::read(&path).map_err(|source| Error::Io { path: path.display().to_string(), source })?.into(),
        };
        let font =
            Font::new(spec, data).map_err(|message| Error::Invalid { path: path.display().to_string(), message })?;
        self.list.push(font);
        self.index.insert(spec.into(), self.list.len() - 1);
        Ok(self.list.len() - 1)
    }
}
