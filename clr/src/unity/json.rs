//! The scene's JSON values, borrowed from the file's text: a key or a string is copied only if it holds an escape. Same
//! reading rules as `serde_json::Value` (an absent key is `Null`), several times cheaper to build on a console.

use serde::de::{DeserializeSeed, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use std::borrow::Cow;

pub enum J<'a> {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    String(Cow<'a, str>),
    Array(Vec<J<'a>>),
    Object(Fields<'a>),
}

pub type Fields<'a> = Vec<(Cow<'a, str>, J<'a>)>;

/// Keys of an object to decode; a key with no sub-keys is decoded whole, the others are skipped unread.
pub struct Keep(pub &'static str, pub &'static [Keep]);

impl<'a> J<'a> {
    /// Decodes the `keep` keys of `text` (all of them if empty); text that is not JSON is `Null`.
    pub fn parse(text: &'a str, keep: &'static [Keep]) -> J<'a> {
        Seed(keep).deserialize(&mut serde_json::Deserializer::from_str(text)).unwrap_or(J::Null)
    }
    pub fn get(&self, key: &str) -> Option<&J<'a>> {
        self.as_object()?.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    pub fn is_null(&self) -> bool {
        matches!(self, J::Null)
    }
    pub fn as_bool(&self) -> Option<bool> {
        if let J::Bool(v) = self { Some(*v) } else { None }
    }
    pub fn as_i64(&self) -> Option<i64> {
        if let J::Int(v) = self { Some(*v) } else { None }
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            J::Int(v) => Some(*v as f64),
            J::Float(v) => Some(*v),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        if let J::String(v) = self { Some(v) } else { None }
    }
    pub fn as_array(&self) -> Option<&Vec<J<'a>>> {
        if let J::Array(v) = self { Some(v) } else { None }
    }
    pub fn as_object(&self) -> Option<&Fields<'a>> {
        if let J::Object(v) = self { Some(v) } else { None }
    }
}

impl<'a> std::ops::Index<&str> for J<'a> {
    type Output = J<'a>;
    fn index(&self, key: &str) -> &J<'a> {
        self.get(key).unwrap_or(&J::Null)
    }
}

struct Seed(&'static [Keep]);

/// A key or string, borrowed when the text holds it as is.
struct Text;

impl<'de> DeserializeSeed<'de> for Text {
    type Value = Cow<'de, str>;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Cow<'de, str>, D::Error> {
        d.deserialize_str(self)
    }
}

impl<'de> Visitor<'de> for Text {
    type Value = Cow<'de, str>;
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a string")
    }
    fn visit_borrowed_str<E>(self, v: &'de str) -> Result<Cow<'de, str>, E> {
        Ok(Cow::Borrowed(v))
    }
    fn visit_str<E>(self, v: &str) -> Result<Cow<'de, str>, E> {
        Ok(Cow::Owned(v.to_owned()))
    }
}

impl<'de> DeserializeSeed<'de> for Seed {
    type Value = J<'de>;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<J<'de>, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Seed {
    type Value = J<'de>;
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a JSON value")
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<J<'de>, A::Error> {
        let mut out = vec![];
        while let Some(key) = map.next_key_seed(Text)? {
            match self.0.iter().find(|k| k.0 == key) {
                Some(Keep(_, sub)) => out.push((key, map.next_value_seed(Seed(sub))?)),
                None if self.0.is_empty() => out.push((key, map.next_value_seed(Seed(&[]))?)),
                None => drop(map.next_value::<IgnoredAny>()?),
            }
        }
        Ok(J::Object(out))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<J<'de>, A::Error> {
        let mut out = vec![];
        while let Some(v) = seq.next_element_seed(Seed(&[]))? {
            out.push(v);
        }
        Ok(J::Array(out))
    }
    fn visit_unit<E>(self) -> Result<J<'de>, E> {
        Ok(J::Null)
    }
    fn visit_bool<E>(self, v: bool) -> Result<J<'de>, E> {
        Ok(J::Bool(v))
    }
    fn visit_i64<E>(self, v: i64) -> Result<J<'de>, E> {
        Ok(J::Int(v))
    }
    fn visit_u64<E>(self, v: u64) -> Result<J<'de>, E> {
        Ok(i64::try_from(v).map_or(J::Float(v as f64), J::Int))
    }
    fn visit_f64<E>(self, v: f64) -> Result<J<'de>, E> {
        Ok(J::Float(v))
    }
    fn visit_borrowed_str<E>(self, v: &'de str) -> Result<J<'de>, E> {
        Ok(J::String(Cow::Borrowed(v)))
    }
    fn visit_str<E>(self, v: &str) -> Result<J<'de>, E> {
        Ok(J::String(Cow::Owned(v.to_owned())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_read_like_serde_json() {
        let text = r#"{"a":{"x":1,"y":-2.5,"z":[true,null,"é\n"]},"b":18446744073709551615,"c":"plain"}"#;
        let v = J::parse(text, &[]);
        assert_eq!((v["a"]["x"].as_i64(), v["a"]["x"].as_f64(), v["a"]["y"].as_f64(), v["a"]["y"].as_i64()), (Some(1), Some(1.0), Some(-2.5), None));
        let z = v["a"]["z"].as_array().unwrap();
        assert_eq!((z[0].as_bool(), z[1].is_null(), z[2].as_str()), (Some(true), true, Some("é\n")));
        assert_eq!((v["b"].as_i64(), v["b"].as_f64(), v["c"].as_str(), v["none"]["deep"].is_null()), (None, Some(u64::MAX as f64), Some("plain"), true));
        let kept = J::parse(text, const { &[Keep("a", &[Keep("y", &[])])] });
        assert_eq!((kept["a"]["y"].as_f64(), kept["a"]["x"].is_null(), kept["c"].is_null()), (Some(-2.5), true, true));
        assert!(J::parse("not json", &[]).is_null());
    }
}
