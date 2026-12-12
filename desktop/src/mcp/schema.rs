// SPDX-License-Identifier: MIT
//! Bounded, closed-world subset of MCP inputSchema. Annotations are inert.
//! No network lookup, dynamic expressions, regex engine, coercion or defaults.
//! Content checks catch recognizable credentials. They cannot prove a value
//! is public. The user must approve exactly what the selected tool receives.
use crate::proof::Result;
use base64::{
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
    Engine as _,
};
use serde::{
    de::{self, MapAccess, SeqAccess, Visitor},
    Deserialize, Deserializer,
};
use serde_json::{Map, Number, Value};
use std::{collections::BTreeSet, fmt};

type Check<T = ()> = std::result::Result<T, &'static str>;
const SIZE: usize = 8192;
const LARGE: &str = "Use a JSON object of at most 8 KiB, six levels deep and 256 values.";
const UNSUPPORTED: &str =
    "This tool needs an unsupported schema feature. Choose a tool with explicit, bounded inputs.";
const SCHEMA: &str = "The tool's input schema is invalid or too complex.";
const FIELDS: &str =
    "Use distinct ASCII field names without punctuation other than underscores and hyphens.";
const SECRET: &str =
    "Keep credentials, authorization headers and session tokens out of tool inputs.";
const TEXT: &str = "Remove control characters and invisible direction or formatting marks.";
const TYPE: &str =
    "Check the argument types against the tool's schema. Values are never converted.";
const CHOICE: &str = "Use one of the allowed choices for this argument.";
const UNKNOWN: &str = "Remove fields not explicitly listed by the tool.";
const MISSING: &str = "Supply all required tool arguments.";
const RANGE: &str = "An argument falls outside the allowed number, length or count range.";
const OBJECT: &str = "Tool arguments must be a JSON object.";
const INVALID: &str = "Use valid JSON without duplicate keys, including in nested objects.";
const MAX_NUMBER: f64 = 9007199254740991.0;

fn alias(s: &str) -> String {
    s.bytes()
        .filter(u8::is_ascii_alphanumeric)
        .map(|b| b.to_ascii_lowercase() as char)
        .collect()
}
fn identifier(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.as_bytes()[0].is_ascii_alphabetic()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}
fn field(name: &str, seen: &mut BTreeSet<String>) -> Check {
    let key = alias(name);
    if !identifier(name)
        || matches!(
            key.as_str(),
            "prototype"
                | "constructor"
                | "tostring"
                | "valueof"
                | "hasownproperty"
                | "inputrequests"
                | "inputresponses"
                | "xmcpheader"
        )
        || !seen.insert(key.clone())
    {
        return Err(FIELDS);
    }
    if matches!(
        key.as_str(),
        "key"
            | "auth"
            | "pin"
            | "pwd"
            | "otp"
            | "sid"
            | "session"
            | "jwt"
            | "bearer"
            | "csrf"
            | "token"
            | "passcode"
            | "authorization"
            | "xauth"
            | "apikeys"
    ) || [
        "password",
        "passwd",
        "passphrase",
        "credential",
        "privatekey",
        "secret",
        "apikey",
        "accesskey",
        "authkey",
        "authheader",
        "sessionkey",
        "signingkey",
        "clientkey",
        "cookie",
        "sessionid",
        "authorization",
        "seedphrase",
        "recoveryphrase",
        "sshkey",
        "bearertoken",
        "accesstoken",
        "refreshtoken",
        "authtoken",
    ]
    .iter()
    .any(|s| key.contains(s))
        || key.ends_with("token")
    {
        return Err(SECRET);
    }
    Ok(())
}
fn looks_sensitive(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    let compact: String = lower
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '\'' | '"' | '_' | '-'))
        .collect();
    for mark in [
        "authorization",
        "bearer",
        "password",
        "passphrase",
        "passwd",
        "cookie",
        "apikey",
        "accesstoken",
        "refreshtoken",
        "sessionid",
        "authtoken",
        "secret",
        "privatekey",
        "clientsecret",
    ] {
        if compact.contains(&format!("{mark}:")) || compact.contains(&format!("{mark}=")) {
            return true;
        }
    }
    if [
        "-----begin private key",
        "-----begin rsa private key",
        "-----begin openssh private key",
        "-----begin ec private key",
        "bearer ",
        "token=",
        "signature=",
        "%40",
        "%3a%2f%2f",
        "github_pat_",
        "ghp_",
        "gho_",
        "ghs_",
        "ghu_",
        "ghr_",
        "xoxb-",
        "xoxp-",
        "sk-proj-",
        "sk-ant-",
        "sk-or-",
        "sk_live_",
        "sk_test_",
        "rk_live_",
        "x-amz-signature",
        "client_secret",
    ]
    .iter()
    .any(|m| lower.contains(m))
    {
        return true;
    }
    if lower.split("://").skip(1).any(|part| {
        part.split(['/', '?', '#', ' '])
            .next()
            .is_some_and(|v| v.contains('@'))
    }) {
        return true;
    }
    let words: Vec<_> = s.split_whitespace().collect();
    if words.windows(2).any(|w| {
        w[0].eq_ignore_ascii_case("basic")
            && STANDARD
                .decode(w[1])
                .or_else(|_| STANDARD_NO_PAD.decode(w[1]))
                .is_ok_and(|raw| raw.contains(&b':'))
    }) {
        return true;
    }
    s.split(|c: char| !c.is_ascii_alphanumeric() && !"-_.".contains(c))
        .any(|word| {
            let v = word.to_ascii_lowercase();
            (word.len() >= 12
                && (v.starts_with("sk-")
                    || v.starts_with("aiza")
                    || v.starts_with("akia")
                    || v.starts_with("asia")))
                || (v.starts_with("eyj") && v.matches('.').count() >= 2)
                || (word.len() >= 32
                    && (word.bytes().all(|b| b.is_ascii_hexdigit())
                        || (word.bytes().any(|b| b.is_ascii_uppercase())
                            && word.bytes().any(|b| b.is_ascii_lowercase())
                            && word.bytes().any(|b| b.is_ascii_digit()))))
        })
}
fn safe_text(s: &str, annotation: bool) -> Check {
    if s.chars().any(|c|(c.is_control() && !(annotation && matches!(c,'\n'|'\r'|'\t'))) ||
        matches!(c,'\u{ad}'|'\u{61c}'|'\u{180e}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}')){
        return Err(TEXT);
    }
    if looks_sensitive(s) {
        return Err(SECRET);
    }
    Ok(())
}
fn number(v: &Value) -> Check<f64> {
    v.as_f64()
        .filter(|n| n.is_finite() && n.abs() <= MAX_NUMBER)
        .ok_or(RANGE)
}
fn inspect(value: &Value, depth: usize, left: &mut usize) -> Check {
    if depth > 6 || *left == 0 {
        return Err(LARGE);
    }
    *left -= 1;
    match value {
        Value::Object(obj) => {
            let mut names = BTreeSet::new();
            for (k, v) in obj {
                field(k, &mut names)?;
                inspect(v, depth + 1, left)?
            }
        }
        Value::Array(a) => {
            for v in a {
                inspect(v, depth + 1, left)?
            }
        }
        Value::String(s) => safe_text(s, false)?,
        Value::Number(_) => {
            number(value)?;
        }
        _ => (),
    }
    Ok(())
}
fn arguments(args: &Value) -> Check {
    if !args.is_object() {
        return Err(OBJECT);
    }
    inspect(args, 0, &mut 256)?;
    if serde_json::to_vec(args).map_err(|_| INVALID)?.len() > SIZE {
        return Err(LARGE);
    }
    Ok(())
}

// Preserve every map entry until duplicate checks, before serde_json::Value
// can replace one key with another (including JSON-escaped aliases).
struct Strict(Value);
impl<'de> Deserialize<'de> for Strict {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct Input;
        impl<'de> Visitor<'de> for Input {
            type Value = Strict;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("JSON")
            }
            fn visit_bool<E: de::Error>(self, b: bool) -> std::result::Result<Strict, E> {
                Ok(Strict(b.into()))
            }
            fn visit_i64<E: de::Error>(self, n: i64) -> std::result::Result<Strict, E> {
                Ok(Strict(n.into()))
            }
            fn visit_u64<E: de::Error>(self, n: u64) -> std::result::Result<Strict, E> {
                Ok(Strict(n.into()))
            }
            fn visit_f64<E: de::Error>(self, n: f64) -> std::result::Result<Strict, E> {
                Ok(Strict(Value::Number(
                    Number::from_f64(n).ok_or_else(|| E::custom(INVALID))?,
                )))
            }
            fn visit_str<E: de::Error>(self, s: &str) -> std::result::Result<Strict, E> {
                Ok(Strict(s.into()))
            }
            fn visit_unit<E: de::Error>(self) -> std::result::Result<Strict, E> {
                Ok(Strict(Value::Null))
            }
            fn visit_map<M: MapAccess<'de>>(
                self,
                mut m: M,
            ) -> std::result::Result<Strict, M::Error> {
                let mut obj = Map::new();
                while let Some((k, v)) = m.next_entry::<String, Strict>()? {
                    if obj.insert(k, v.0).is_some() {
                        return Err(de::Error::custom(INVALID));
                    }
                }
                Ok(Strict(Value::Object(obj)))
            }
            fn visit_seq<S: SeqAccess<'de>>(
                self,
                mut seq: S,
            ) -> std::result::Result<Strict, S::Error> {
                let mut v = vec![];
                while let Some(el) = seq.next_element::<Strict>()? {
                    v.push(el.0)
                }
                Ok(Strict(Value::Array(v)))
            }
        }
        d.deserialize_any(Input)
    }
}
pub fn parse_args(raw: &str) -> Result<Value> {
    if raw.len() > SIZE {
        return Err(LARGE.into());
    }
    let args = serde_json::from_str::<Strict>(raw).map_err(|_| INVALID)?.0;
    arguments(&args)?;
    Ok(args)
}

fn schema_tree(s: &Value, depth: usize, left: &mut usize) -> Check {
    if depth > 20 || *left == 0 {
        return Err(SCHEMA);
    }
    *left -= 1;
    match s {
        Value::Object(obj) => {
            for (k, v) in obj {
                if alias(k) == "xmcpheader"
                    || (k == "$ref" && !v.as_str().is_some_and(|r| r.starts_with("#/$defs/")))
                {
                    return Err(UNSUPPORTED);
                }
                schema_tree(v, depth + 1, left)?;
            }
        }
        Value::Array(items) => {
            for item in items {
                schema_tree(item, depth + 1, left)?
            }
        }
        _ => (),
    }
    Ok(())
}
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(m), Value::Number(n)) => m.as_f64() == n.as_f64(),
        (Value::Array(m), Value::Array(n)) => {
            m.len() == n.len() && m.iter().zip(n).all(|(x, y)| same(x, y))
        }
        (Value::Object(m), Value::Object(n)) => {
            m.len() == n.len() && m.iter().all(|(k, v)| n.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}
fn distinct(a: &[Value]) -> bool {
    a.iter()
        .enumerate()
        .all(|(i, x)| a[..i].iter().all(|y| !same(x, y)))
}
fn bounds(s: &Value, min: &str, max: &str) -> Check<(u64, u64)> {
    let read = |k: &str, d: u64| match s.get(k) {
        Some(n) => n.as_u64().ok_or(SCHEMA),
        None => Ok(d),
    };
    let range = (read(min, 0)?, read(max, u64::MAX)?);
    if range.0 > range.1 {
        return Err(SCHEMA);
    }
    Ok(range)
}
fn size(s: &Value, min: &str, max: &str, n: usize) -> Check {
    let (low, high) = bounds(s, min, max)?;
    if !(low..=high).contains(&(n as u64)) {
        return Err(RANGE);
    }
    Ok(())
}
fn scalar(kind: &str, s: &Value, v: &Value) -> Check {
    match kind {
        "number" | "integer" if v.is_number() => {
            let n = number(v)?;
            if kind == "integer" && n.fract() != 0.0 {
                return Err(TYPE);
            }
            if s["minimum"].as_f64().is_some_and(|b| n < b)
                || s["maximum"].as_f64().is_some_and(|b| n > b)
                || s["exclusiveMinimum"].as_f64().is_some_and(|b| n <= b)
                || s["exclusiveMaximum"].as_f64().is_some_and(|b| n >= b)
                || s["multipleOf"]
                    .as_u64()
                    .is_some_and(|b| b == 0 || (n as i64) % (b as i64) != 0)
            {
                return Err(RANGE);
            }
            Ok(())
        }
        "string" if v.is_string() => size(
            s,
            "minLength",
            "maxLength",
            v.as_str().unwrap().chars().count(),
        ),
        "boolean" if v.is_boolean() => Ok(()),
        "null" if v.is_null() => Ok(()),
        _ => Err(TYPE),
    }
}
fn reference<'a>(root: &'a Value, s: &Value) -> Check<&'a Value> {
    let name = s["$ref"]
        .as_str()
        .and_then(|r| r.strip_prefix("#/$defs/"))
        .filter(|n| identifier(n))
        .ok_or(UNSUPPORTED)?;
    root["$defs"].get(name).ok_or(SCHEMA)
}
fn kind(s: &Value) -> Check<&str> {
    if let Some(t) = s.get("type") {
        return t.as_str().ok_or(UNSUPPORTED);
    }
    if s.get("anyOf").is_some() {
        return Ok("choice");
    }
    if s.get("$ref").is_some() {
        return Ok("ref");
    }
    // JSON Schema permits primitive literals with no redundant type.
    let sample = s
        .get("const")
        .or_else(|| s["enum"].get(0))
        .ok_or(UNSUPPORTED)?;
    match sample {
        Value::Bool(_) => Ok("boolean"),
        Value::String(_) => Ok("string"),
        Value::Null => Ok("null"),
        Value::Number(_) => Ok("number"),
        _ => Err(UNSUPPORTED),
    }
}
fn attributes(kind: &str, s: &Value, root: bool) -> Check {
    for (k, v) in s.as_object().ok_or(SCHEMA)? {
        match k.as_str() {
            "$schema"
                if root
                    && matches!(
                        v.as_str(),
                        Some(
                            "https://json-schema.org/draft/2020-12/schema"
                                | "https://json-schema.org/draft/2020-12/schema#"
                        )
                    ) =>
            {
                ()
            }
            "$defs" if root => (),
            "title" | "description" | "$comment" => safe_text(v.as_str().ok_or(SCHEMA)?, true)?,
            "examples" | "example" | "default" => inspect(v, 0, &mut 256)?,
            "deprecated" | "readOnly" | "writeOnly" if v.is_boolean() => (),
            "type" if !matches!(kind, "choice" | "ref") => (),
            "$ref" if kind == "ref" => (),
            "anyOf" if kind == "choice" => (),
            "properties"
            | "required"
            | "additionalProperties"
            | "minProperties"
            | "maxProperties"
                if kind == "object" =>
            {
                ()
            }
            "items" | "minItems" | "maxItems" | "uniqueItems" if kind == "array" => (),
            "minLength" | "maxLength" if kind == "string" => (),
            "minimum" | "maximum" | "exclusiveMinimum" | "exclusiveMaximum"
                if matches!(kind, "number" | "integer") =>
            {
                number(v)?;
            }
            "multipleOf"
                if kind == "integer"
                    && v.as_u64().is_some_and(|n| n > 0 && n <= MAX_NUMBER as u64) =>
            {
                ()
            }
            "const" | "enum"
                if matches!(kind, "null" | "boolean" | "integer" | "number" | "string") =>
            {
                ()
            }
            _ => return Err(UNSUPPORTED),
        }
    }
    Ok(())
}
struct Compiler<'a> {
    root: &'a Value,
    budget: usize,
}
impl Compiler<'_> {
    fn node(&mut self, s: &Value, depth: usize, in_def: bool) -> Check {
        if depth > 6 || self.budget == 0 {
            return Err(SCHEMA);
        }
        self.budget -= 1;
        let t = kind(s)?;
        attributes(t, s, std::ptr::eq(s, self.root))?;
        match t {
            "object" => {
                // Missing additionalProperties is tightened to false. Arbitrary
                // dictionaries are never an open channel for undeclared fields.
                if s.get("additionalProperties").is_some_and(|x| x != false) {
                    return Err(UNSUPPORTED);
                }
                let empty = Map::new();
                let props = match s.get("properties") {
                    None => &empty,
                    Some(p) => p.as_object().ok_or(SCHEMA)?,
                };
                let mut names = BTreeSet::new();
                for (k, child) in props {
                    field(k, &mut names)?;
                    self.node(child, depth + 1, in_def)?;
                }
                let mut required = BTreeSet::new();
                if let Some(a) = s.get("required") {
                    for k in a.as_array().ok_or(SCHEMA)? {
                        let name = k.as_str().ok_or(SCHEMA)?;
                        if !props.contains_key(name) || !required.insert(name) {
                            return Err(SCHEMA);
                        }
                    }
                }
                let (min, max) = bounds(s, "minProperties", "maxProperties")?;
                if min > props.len() as u64 || max < (required.len() as u64) {
                    return Err(SCHEMA);
                }
            }
            "array" => {
                let range = bounds(s, "minItems", "maxItems")?;
                if range.0 > 255 || s.get("uniqueItems").is_some_and(|u| !u.is_boolean()) {
                    return Err(SCHEMA);
                }
                self.node(s.get("items").ok_or(UNSUPPORTED)?, depth + 1, in_def)?;
            }
            "ref" if !in_def => {
                // One hop inside the root only. Definitions cannot themselves
                // reference anything, preventing cycles and expansion attacks.
                self.node(reference(self.root, s)?, depth, true)?;
            }
            "choice" => {
                let branches = s["anyOf"]
                    .as_array()
                    .filter(|a| (1..=8).contains(&a.len()))
                    .ok_or(SCHEMA)?;
                let mut nullable = false;
                let mut complex = false;
                for child in branches {
                    let k = kind(child)?;
                    if k == "choice" {
                        return Err(UNSUPPORTED);
                    }
                    nullable |= k == "null";
                    complex |= matches!(k, "array" | "object" | "ref");
                    self.node(child, depth, in_def)?;
                }
                if complex && !(branches.len() == 2 && nullable) {
                    return Err(UNSUPPORTED);
                }
            }
            "string" | "integer" | "number" | "boolean" | "null" => {
                if t == "string" && bounds(s, "minLength", "maxLength")?.0 > SIZE as u64 {
                    return Err(SCHEMA);
                }
                for lo in ["minimum", "exclusiveMinimum"] {
                    for hi in ["maximum", "exclusiveMaximum"] {
                        if let (Some(a), Some(b)) = (s[lo].as_f64(), s[hi].as_f64()) {
                            if a > b || (a == b && (lo != "minimum" || hi != "maximum")) {
                                return Err(SCHEMA);
                            }
                        }
                    }
                }
                if let Some(c) = s.get("const") {
                    inspect(c, 0, &mut 1)?;
                    scalar(t, s, c)?;
                }
                if let Some(v) = s.get("enum") {
                    let a = v
                        .as_array()
                        .filter(|v| (1..=64).contains(&v.len()) && distinct(v))
                        .ok_or(SCHEMA)?;
                    if s.get("const")
                        .is_some_and(|c| !a.iter().any(|item| same(item, c)))
                    {
                        return Err(SCHEMA);
                    }
                    for item in a {
                        inspect(item, 0, &mut 1)?;
                        scalar(t, s, item)?;
                    }
                }
            }
            _ => return Err(UNSUPPORTED),
        }
        Ok(())
    }
}
fn compile(s: &Value) -> Check {
    if s["type"] != "object" {
        return Err(UNSUPPORTED);
    }
    schema_tree(s, 0, &mut 2048)?;
    if serde_json::to_vec(s).map_err(|_| SCHEMA)?.len() > 32768 {
        return Err(SCHEMA);
    }
    let mut compiler = Compiler {
        root: s,
        budget: 128,
    };
    if let Some(defs) = s.get("$defs") {
        for (name, def) in defs.as_object().ok_or(SCHEMA)? {
            if !identifier(name) {
                return Err(SCHEMA);
            }
            compiler.node(def, 0, true)?;
        }
    }
    compiler.node(s, 0, false)
}
fn matches_node(root: &Value, s: &Value, x: &Value) -> Check {
    match kind(s)? {
        "object" => {
            let obj = x.as_object().ok_or(TYPE)?;
            if let Some(keys) = s["required"].as_array() {
                if keys
                    .iter()
                    .any(|k| !obj.contains_key(k.as_str().unwrap_or_default()))
                {
                    return Err(MISSING);
                }
            }
            for (k, v) in obj {
                matches_node(root, s["properties"].get(k).ok_or(UNKNOWN)?, v)?;
            }
            size(s, "minProperties", "maxProperties", obj.len())
        }
        "array" => {
            let a = x.as_array().ok_or(TYPE)?;
            size(s, "minItems", "maxItems", a.len())?;
            if s["uniqueItems"] == true && !distinct(a) {
                return Err("This list cannot contain duplicate items.");
            }
            for item in a {
                matches_node(root, &s["items"], item)?
            }
            Ok(())
        }
        "choice" => {
            if s["anyOf"]
                .as_array()
                .ok_or(SCHEMA)?
                .iter()
                .any(|branch| matches_node(root, branch, x).is_ok())
            {
                Ok(())
            } else {
                Err(CHOICE)
            }
        }
        "ref" => matches_node(root, reference(root, s)?, x),
        t => {
            scalar(t, s, x)?;
            if s.get("const").is_some_and(|c| !same(c, x))
                || s["enum"]
                    .as_array()
                    .is_some_and(|a| !a.iter().any(|e| same(e, x)))
            {
                return Err(CHOICE);
            }
            Ok(())
        }
    }
}
pub fn check(schema: &Value) -> Result<()> {
    compile(schema).map_err(str::to_owned)
}
pub fn validate(schema: &Value, args: &Value) -> Result<()> {
    check(schema)?;
    arguments(args)?;
    matches_node(schema, schema, args).map_err(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn single(s: Value) -> Value {
        json!({"type":"object","properties":{"arg":s},"required":["arg"]})
    }
    #[test]
    fn accepts_explicit_fields_with_annotations_without_defaulting() {
        let s = json!({"$schema":"https://json-schema.org/draft/2020-12/schema",
            "title":"Weather lookup","description":"Basic arithmetic\nUses whole days.",
            "type":"object","additionalProperties":false,"required":["city"],
            "properties":{"city":{"type":"string","minLength":1,"maxLength":4,"examples":["Oslo"]},
                "units":{"enum":["metric","imperial"],"default":"metric"},
                "active":{"type":"boolean","deprecated":false}}});
        let v = parse_args(r#"{"city":"東京🌦"}"#).unwrap();
        validate(&s, &v).unwrap();
        assert_eq!(v, json!({"city":"東京🌦"}));
        for bad in [
            json!({}),
            json!({"city":"12345"}),
            json!({"city":"Oslo","units":"other"}),
            json!({"city":"Lima","active":1}),
            json!({"city":"Rome","extra":null}),
        ] {
            assert!(validate(&s, &bad).is_err());
        }
        validate(&json!({"type":"object"}), &json!({})).unwrap();
        assert!(validate(&json!({"type":"object"}), &json!({"surprise":1})).is_err());
    }
    #[test]
    fn pydantic_nullable_ref_and_primitive_alternatives() {
        let s = json!({"type":"object","$defs":{"Page":{"type":"object","required":["count"],"properties":{
            "count":{"type":"integer","minimum":1,"maximum":5}}}},
            "properties":{"page":{"anyOf":[{"$ref":"#/$defs/Page"},{"type":"null"}],"default":null},
                "selector":{"anyOf":[{"const":"all"},{"type":"boolean"},{"type":"integer","minimum":0}]}}});
        for v in [
            json!({"page":null,"selector":false}),
            json!({"page":{"count":2},"selector":"all"}),
            json!({"selector":3}),
        ] {
            validate(&s, &v).unwrap()
        }
        for v in [
            json!({"page":{}}),
            json!({"page":{"count":6}}),
            json!({"selector":"3"}),
            json!({"selector":-1}),
        ] {
            assert!(validate(&s, &v).is_err());
        }
    }
    #[test]
    fn nested_closed_objects_and_typed_unique_arrays() {
        let s = single(
            json!({"type":"array","minItems":1,"maxItems":2,"uniqueItems":true,
            "items":{"type":"object","required":["x"],"properties":{"x":{"type":"integer"}}}}),
        );
        validate(&s, &json!({"arg":[{"x":1},{"x":2}]})).unwrap();
        for a in [
            json!([]),
            json!([{"x":1},{"x":1.0}]),
            json!([{"x":1,"y":2}]),
            json!([{"x":"1"}]),
            json!([{"x":1},{"x":2},{"x":3}]),
        ] {
            assert!(validate(&s, &json!({"arg":a})).is_err());
        }
        let s = single(json!({"type":"object","minProperties":1,"maxProperties":1,
            "properties":{"x":{"type":"null"},"y":{"type":"boolean"}}}));
        validate(&s, &json!({"arg":{"x":null}})).unwrap();
        assert!(validate(&s, &json!({"arg":{"x":null,"y":true}})).is_err());
    }
    #[test]
    fn numeric_bounds_are_exact_and_never_coerced() {
        let s = single(json!({"type":"integer","minimum":-2,"exclusiveMaximum":6,"multipleOf":2}));
        for n in [json!(-2), json!(0), json!(4.0)] {
            validate(&s, &json!({"arg":n})).unwrap()
        }
        for n in [
            json!(-4),
            json!(1),
            json!(2.5),
            json!(6),
            json!("4"),
            json!(true),
        ] {
            assert!(validate(&s, &json!({"arg":n})).is_err());
        }
        let s = single(json!({"type":"number","exclusiveMinimum":1,"maximum":1.75}));
        assert!(validate(&s, &json!({"arg":1})).is_err());
        validate(&s, &json!({"arg":1.75})).unwrap();
        let s = single(json!({"type":"number"}));
        assert!(validate(&s, &json!({"arg":9007199254740992u64})).is_err());
    }
    #[test]
    fn no_dynamic_schema_or_arbitrary_headers() {
        for bad in [
            json!({"type":"string","pattern":"."}),
            json!({"type":"string","format":"uri"}),
            json!({"type":"string","x-mcp-header":"Authorization"}),
            json!({"type":"string","examples":[{"X-MCP-HEADER":"dest"}]}),
            json!({"type":"object","additionalProperties":true}),
            json!({"type":"object","patternProperties":{}}),
            json!({"type":"string","contentEncoding":"base64"}),
            json!({"type":"object","oneOf":[{}]}),
            json!({"type":"object","$dynamicRef":"#node"}),
            json!({"type":["string","null"]}),
            json!({"type":"integer","maximum":3,"exclusiveMinimum":3}),
            json!({"type":"integer","multipleOf":0}),
            json!({"type":"array"}),
            json!({"type":"string","enum":[]}),
            json!({"enum":[1,1.0]}),
            json!({"type":"string","minLength":3,"maxLength":2}),
            json!({"type":"object","required":["unknown"]}),
            json!({"type":"object","required":["x","x"],"properties":{"x":{"type":"null"}}}),
            json!({"anyOf":[{"type":"string"},{"type":"object"}]}),
        ] {
            assert!(check(&single(bad.clone())).is_err(), "{bad}");
        }
    }
    #[test]
    fn no_remote_missing_recursive_or_multi_hop_refs() {
        for target in [
            "https://example.org/s",
            "file:///schema",
            "data:text/plain,{}",
            "#",
            "#/$defs/none",
            "#/$defs/a/b",
        ] {
            assert!(check(&single(json!({"$ref":target}))).is_err());
        }
        for target in ["#/$defs/a", "#/$defs/b"] {
            let mut s = single(json!({"$ref":"#/$defs/a"}));
            s["$defs"] = json!({"a":{"$ref":target},"b":{"type":"number"}});
            assert!(check(&s).is_err());
        }
    }
    #[test]
    fn secret_names_and_values_never_echo() {
        for key in [
            "api-key",
            "Api_Key",
            "accessToken",
            "Secret",
            "jwt",
            "auth_header",
            "authorization",
            "userPassword",
            "clientSecret",
            "sessionId",
            "ssh_key",
            "refresh_token",
            "credentials",
            "cookie",
            "privateKey",
        ] {
            let s = json!({"type":"object","properties":{(key):{"type":"string"}}});
            assert!(check(&s).is_err(), "{key}");
            let raw = json!({"nested":[{(key):"private_arg_123"}]}).to_string();
            let err = parse_args(&raw).unwrap_err();
            assert!(!err.contains("private_arg_123"));
        }
        for sensitive in [
            "https://user:password@example.org/path",
            "host?api_key=value",
            "Authorization: Basic value",
            "Basic YTpi",
            "bearer example",
            "sk-proj-FAKE",
            "xoxb-fixture",
            "github_pat_sample",
            "AKIA0123456789EXAMPL",
            "eyJxx.example.abc",
            "password = no",
            "{\"api_key\":\"no\"}",
            "-----BEGIN OPENSSH PRIVATE KEY-----",
            "ghp_sample",
        ] {
            let v = json!({"arg":sensitive});
            let err = validate(&single(json!({"type":"string"})), &v).unwrap_err();
            assert_eq!(err, SECRET);
            assert!(parse_args(&v.to_string()).is_err());
        }
    }
    #[test]
    fn duplicate_and_spoofed_field_names_rejected_at_every_level() {
        for raw in [
            r#"{"x":1,"x":2}"#,
            r#"{"list":[{"k":1,"\u006b":2}]}"#,
            r#"{"firstName":"A","first_name":"B"}"#,
            r#"{"x":{"City":1,"city":2}}"#,
            r#"{"__proto__":"x"}"#,
            r#"{"constructor":0}"#,
            r#"{"_meta":{}}"#,
            r#"{"аpp":"fake"}"#,
            r#"{"value":"\u0000"}"#,
            r#"{"value":"ab\ncd"}"#,
            r#"{"value":"abc\u202E"}"#,
            r#"{"v":"\u200B"}"#,
            r#"{"a":1} {}"#,
            r#"null"#,
            r#"[]"#,
        ] {
            assert!(parse_args(raw).is_err(), "{raw}");
        }
        let aliases =
            json!({"type":"object","properties":{"aB":{"type":"null"},"a-b":{"type":"string"}}});
        assert!(check(&aliases).is_err());
    }
    #[test]
    fn byte_depth_count_and_definition_limits() {
        let s = single(json!({"type":"string"}));
        let spare = SIZE - r#"{"arg":""}"#.len();
        let v = json!({"arg":"x".repeat(spare)});
        assert_eq!(v.to_string().len(), SIZE);
        validate(&s, &parse_args(&v.to_string()).unwrap()).unwrap();
        assert!(parse_args(&format!(" {v}")).is_err());
        assert!(validate(&s, &json!({"arg":"✓".repeat(spare)})).is_err());
        let mut a = json!(1);
        let mut nested = json!({"type":"integer"});
        for _ in 0..7 {
            a = json!([a]);
            nested = json!({"type":"array","items":nested});
        }
        assert!(check(&single(nested)).is_err());
        assert!(parse_args(&json!({"arg":a}).to_string()).is_err());
        assert!(parse_args(&json!({"arg":vec![0;256]}).to_string()).is_err());
        let mut props = Map::new();
        for n in 0..129 {
            props.insert(format!("v{n}"), json!({"type":"null"}));
        }
        assert!(check(&json!({"type":"object","properties":props})).is_err());
    }
}
