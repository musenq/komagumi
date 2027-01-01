//! 原稿形式のJSON Schema。読み込みに使う型から作るので、形式とずれない。

use schemars::generate::SchemaSettings;
use schemars::{JsonSchema, Schema};
use serde_json::Value;

use crate::edit::round;
use crate::{Book, Page};

/// `pages/NNN.toml` の形
pub fn page() -> Schema {
    generate::<Page>(tr!("komagumi の1ページの原稿", "The manuscript of one komagumi page"))
}

/// `komagumi.toml` の形
pub fn book() -> Schema {
    generate::<Book>(tr!("komagumi の作品全体の設定", "The settings of a whole komagumi project"))
}

fn generate<T: JsonSchema>(title: &str) -> Schema {
    // エディタの多くが読める版にする
    let mut schema = SchemaSettings::draft07().into_generator().into_root_schema_for::<T>();
    schema.insert("title".into(), title.into());
    schema.as_object_mut().into_iter().flat_map(|o| o.values_mut()).for_each(tidy);
    schema
}

/// 読む人とエディタのじゃまになるものを除く
fn tidy(v: &mut Value) {
    match v {
        Value::Object(o) => {
            // 省略できる項目につく null。TOMLでは書けない
            if let Some(Value::Array(types)) = o.get_mut("type") {
                types.retain(|t| t != "null");
                if let [only] = types.as_slice() {
                    let only = only.clone();
                    o.insert("type".into(), only);
                }
            }
            if let Some(Value::Array(any)) = o.get_mut("anyOf") {
                any.retain(|t| t["type"] != "null");
            }
            if o.get("default").is_some_and(|d| d.is_null() || *d == "") {
                o.remove("default");
            }
            o.values_mut().for_each(tidy);
        }
        Value::Array(a) => a.iter_mut().for_each(tidy),
        // f32の誤差
        Value::Number(n) if n.is_f64() => {
            if let Some(f) = n.as_f64() {
                *v = round(f as f32, 4).into();
            }
        }
        _ => {}
    }
}
