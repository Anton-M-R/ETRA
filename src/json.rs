//! Preserve format-1 record identity, including Unicode, indentation and exponent spelling.

use crate::error::{Error, Result, ensure};
use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::Path;

struct Strict(Value);

impl<'de> Deserialize<'de> for Strict {
    fn deserialize<D: Deserializer<'de>>(de: D) -> std::result::Result<Self, D::Error> {
        struct Json;
        impl<'de> Visitor<'de> for Json {
            type Value = Strict;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("valid JSON")
            }
            fn visit_bool<E>(self, b: bool) -> std::result::Result<Strict, E> {
                Ok(Strict(b.into()))
            }
            fn visit_i64<E>(self, n: i64) -> std::result::Result<Strict, E> {
                Ok(Strict(n.into()))
            }
            fn visit_u64<E>(self, n: u64) -> std::result::Result<Strict, E> {
                Ok(Strict(n.into()))
            }
            fn visit_f64<E>(self, n: f64) -> std::result::Result<Strict, E> {
                Ok(Strict(n.into()))
            }
            fn visit_str<E>(self, s: &str) -> std::result::Result<Strict, E> {
                Ok(Strict(s.into()))
            }
            fn visit_unit<E>(self) -> std::result::Result<Strict, E> {
                Ok(Strict(Value::Null))
            }
            fn visit_seq<A: SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> std::result::Result<Strict, A::Error> {
                let mut values = Vec::new();
                while let Some(Strict(value)) = seq.next_element()? {
                    values.push(value);
                }
                Ok(Strict(Value::Array(values)))
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<Strict, A::Error> {
                let mut values = Map::new();
                while let Some(key) = map.next_key::<String>()? {
                    if values.contains_key(&key) {
                        return Err(de::Error::custom(format!("Duplicate JSON key: {key}")));
                    }
                    values.insert(key, map.next_value::<Strict>()?.0);
                }
                Ok(Strict(Value::Object(values)))
            }
        }
        de.deserialize_any(Json)
    }
}

pub fn parse(bytes: &[u8]) -> Result<Value> {
    Ok(serde_json::from_slice::<Strict>(bytes)?.0)
}

pub fn read(path: &Path) -> Result<Value> {
    parse_file(path, &std::fs::read(path)?)
}

pub(crate) fn parse_file(path: &Path, bytes: &[u8]) -> Result<Value> {
    parse(bytes).map_err(|e| {
        if bytes
            .split(|b| *b == b'\n')
            .any(|line| line.starts_with(b"<<<<<<< "))
        {
            Error::new(
                "conflict",
                format!("Resolve the Git conflict in {}", path.display()),
            )
        } else {
            Error::new(&e.code, format!("{}: {e}", path.display()))
        }
    })
}

fn write(value: &Value, out: &mut String, depth: usize) {
    match value {
        Value::Object(object) if !object.is_empty() => {
            out.push_str("{\n");
            for (i, (key, child)) in object.iter().enumerate() {
                if i > 0 {
                    out.push_str(",\n");
                }
                out.push_str(&"  ".repeat(depth + 1));
                out.push_str(&serde_json::to_string(key).unwrap());
                out.push_str(": ");
                write(child, out, depth + 1);
            }
            out.push('\n');
            out.push_str(&"  ".repeat(depth));
            out.push('}');
        }
        Value::Array(values) if !values.is_empty() => {
            out.push_str("[\n");
            for (i, child) in values.iter().enumerate() {
                if i > 0 {
                    out.push_str(",\n");
                }
                out.push_str(&"  ".repeat(depth + 1));
                write(child, out, depth + 1);
            }
            out.push('\n');
            out.push_str(&"  ".repeat(depth));
            out.push(']');
        }
        Value::Number(n) if n.is_f64() => {
            let number = format!("{:?}", n.as_f64().unwrap());
            if let Some((mantissa, exponent)) = number.split_once('e') {
                let exponent: i32 = exponent.parse().unwrap();
                out.push_str(&format!("{mantissa}e{exponent:+03}"));
            } else {
                out.push_str(&number);
            }
        }
        _ => out.push_str(&value.to_string()),
    }
}

pub fn encode(value: &Value) -> Vec<u8> {
    let mut out = String::new();
    write(value, &mut out, 0);
    out.push('\n');
    out.into_bytes()
}

pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn fingerprint(path: &Path) -> Result<String> {
    Ok(inspect_file(path)?.0)
}

/// Keep large native files out of memory. Check for blank reports in the same pass.
pub(crate) fn inspect_file(path: &Path) -> Result<(String, bool)> {
    let mut file = File::open(path)?;
    let mut buffer = [0; 16 * 1024];
    let mut state = Sha256::new();
    let mut blank = true;
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            return Ok((format!("{:x}", state.finalize()), blank));
        }
        state.update(&buffer[..n]);
        blank = blank && buffer[..n].iter().all(u8::is_ascii_whitespace);
    }
}

pub fn seal(mut body: Value) -> Value {
    body["digest"] = json!(digest(&encode(&body)));
    body
}

pub fn unseal(data: &Value, label: &str) -> Result<()> {
    let mut body = data.clone();
    let hash = body.as_object_mut().and_then(|o| o.remove("digest"));
    ensure!(
        hash.as_ref().and_then(Value::as_str) == Some(digest(&encode(&body)).as_str()),
        "modified",
        "{label} changed outside engtrace"
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn canonical_decimals() {
        let input = r#"[1e-06,1e-04,1e+20,0.0,1e-17,-0.0]"#;
        let expected = "[\n  1e-06,\n  0.0001,\n  1e+20,\n  0.0,\n  1e-17,\n  -0.0\n]\n";
        assert_eq!(
            encode(&parse(input.as_bytes()).unwrap()),
            expected.as_bytes()
        );
    }

    #[test]
    fn stable_identity_and_strict_input() {
        let fixture = parse(include_bytes!("../tests/fixtures/python-v1.json")).unwrap();
        for (name, record) in fixture["files"].as_object().unwrap() {
            if name.starts_with(".engtrace/records/") {
                unseal(record, name).unwrap();
            }
        }
        unseal(&fixture["release"], "release").unwrap();
        unseal(&fixture["next"], "next").unwrap();
        for bad in [r#"{"a":{"k":1,"k":2}}"#, "[1e3000]", "NaN", "{}{}"] {
            assert!(parse(bad.as_bytes()).is_err());
        }
    }
}
