//! Format-preserving edits to user config files (JSONC, TOML, YAML).
//!
//! Provider configs share files with the user (settings.json, config.toml,
//! config.yaml, …). Kitout only owns the keys it writes: the desired state
//! is a list of key paths and values, applied as edits so comments, ordering
//! and unrelated keys stay as they were.

use std::collections::BTreeMap;

use jsonc_parser::ParseOptions;
use jsonc_parser::cst::{CstInputValue, CstObject, CstRootNode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use toml_edit::{Array, DocumentMut, InlineTable, Item, Table, TableLike, Value as TomlValue};
use yaml_edit::{Document as YamlDocument, YamlFile, YamlValue};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "lowercase")]
pub enum MergeFormat {
    Jsonc,
    Toml,
    Yaml,
}

/// One key kitout wants set. `Secret` is resolved at plan time; its value is
/// never written to the repo or state.
#[derive(Debug, Clone, PartialEq)]
pub enum MergeValue {
    Literal(Value),
    Secret(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct MergeOp {
    pub path: Vec<String>,
    pub value: MergeValue,
}

/// What a provider adapter wants merged into one config file.
#[derive(Debug, Clone, PartialEq)]
pub struct MergeSpec {
    pub format: MergeFormat,
    pub ops: Vec<MergeOp>,
}

/// A concrete edit against the file on disk.
#[derive(Debug, Clone, PartialEq)]
pub enum MergeEdit {
    Set { path: Vec<String>, value: Value },
    Remove { path: Vec<String> },
}

/// Stable key for a key path in config and state.
pub fn path_key(path: &[String]) -> String {
    serde_json::to_string(path).unwrap_or_else(|_| path.join("."))
}

pub fn decode_path(key: &str) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(key).unwrap_or_else(|_| vec![key.to_string()])
}

pub fn display_path(path: &[String]) -> String {
    path.join(".")
}

/// sha256 of the canonical JSON of `value`. State keeps hashes, never values.
pub fn value_hash(value: &Value) -> String {
    crate::state::sha256(canonical(value).to_string().as_bytes())
}

fn canonical(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<(String, Value)> =
                map.iter().map(|(k, v)| (k.clone(), canonical(v))).collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Object(entries.into_iter().collect())
        }
        Value::Array(items) => Value::Array(items.iter().map(canonical).collect()),
        other => other.clone(),
    }
}

/// Reads the whole document as JSON so key values can be compared. Empty
/// files are an empty object; anything but an object at the root is an error.
pub fn parse_doc(text: &str, format: MergeFormat) -> Result<Value, String> {
    match format {
        MergeFormat::Jsonc => parse_jsonc(text),
        MergeFormat::Toml => parse_toml(text),
        MergeFormat::Yaml => parse_yaml(text),
    }
}

/// Whether `text` parses to an object/mapping/table with no keys left, once
/// empty parent objects from removed keys are ignored.
pub fn is_empty(text: &str, format: MergeFormat) -> bool {
    parse_doc(text, format).is_ok_and(|doc| is_effectively_empty(&doc))
}

fn is_effectively_empty(value: &Value) -> bool {
    match value {
        Value::Object(map) => map.values().all(is_effectively_empty),
        _ => false,
    }
}

/// Looks up a key path in a parsed document.
pub fn get_path(doc: &Value, path: &[String]) -> Option<Value> {
    let mut cur = doc;
    for key in path {
        cur = cur.as_object()?.get(key)?;
    }
    Some(cur.clone())
}

fn parse_jsonc(text: &str) -> Result<Value, String> {
    if text.trim().is_empty() {
        return Ok(Value::Object(Default::default()));
    }
    let root = CstRootNode::parse(text, &ParseOptions::default())
        .map_err(|e| format!("invalid JSON: {e}"))?;
    if root.value().is_none() {
        return Ok(Value::Object(Default::default()));
    }
    match root.to_serde_value() {
        Some(value @ Value::Object(_)) => Ok(value),
        Some(_) => Err("expected a JSON object at the top level".into()),
        None => Ok(Value::Object(Default::default())),
    }
}

fn parse_toml(text: &str) -> Result<Value, String> {
    let doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| format!("invalid TOML: {e}"))?;
    Ok(Value::Object(table_to_json(doc.as_table())))
}

fn table_to_json(table: &dyn TableLike) -> serde_json::Map<String, Value> {
    let mut map = serde_json::Map::new();
    for (key, item) in table.iter() {
        if let Some(value) = item_to_json(item) {
            map.insert(key.to_string(), value);
        }
    }
    map
}

fn item_to_json(item: &Item) -> Option<Value> {
    match item {
        Item::None => None,
        Item::Value(value) => Some(toml_value_to_json(value)),
        Item::Table(table) => Some(Value::Object(table_to_json(table))),
        Item::ArrayOfTables(array) => Some(Value::Array(
            array
                .iter()
                .map(|t| Value::Object(table_to_json(t)))
                .collect(),
        )),
    }
}

fn toml_value_to_json(value: &TomlValue) -> Value {
    match value {
        TomlValue::String(s) => Value::String(s.value().clone()),
        TomlValue::Integer(n) => Value::from(*n.value()),
        TomlValue::Float(f) => serde_json::Number::from_f64(*f.value())
            .map(Value::Number)
            .unwrap_or(Value::Null),
        TomlValue::Boolean(b) => Value::Bool(*b.value()),
        TomlValue::Datetime(d) => Value::String(d.value().to_string()),
        TomlValue::Array(items) => Value::Array(items.iter().map(toml_value_to_json).collect()),
        TomlValue::InlineTable(table) => Value::Object(
            table
                .iter()
                .map(|(k, v)| (k.to_string(), toml_value_to_json(v)))
                .collect(),
        ),
    }
}

fn parse_yaml(text: &str) -> Result<Value, String> {
    if text.trim().is_empty() {
        return Ok(Value::Object(Default::default()));
    }
    let value: serde_yaml_ng::Value =
        serde_yaml_ng::from_str(text).map_err(|e| format!("invalid YAML: {e}"))?;
    if value.is_null() {
        return Ok(Value::Object(Default::default()));
    }
    let json = serde_json::to_value(&value).map_err(|e| format!("invalid YAML: {e}"))?;
    match json {
        value @ Value::Object(_) => Ok(value),
        _ => Err("expected a YAML mapping at the top level".into()),
    }
}

/// Applies `edits` to `text`, keeping comments and unrelated formatting.
/// Returns `text` unchanged when there are no edits.
pub fn apply_edits(text: &str, format: MergeFormat, edits: &[MergeEdit]) -> Result<String, String> {
    if edits.is_empty() {
        return Ok(text.to_string());
    }
    match format {
        MergeFormat::Jsonc => edit_jsonc(text, edits),
        MergeFormat::Toml => edit_toml(text, edits),
        MergeFormat::Yaml => edit_yaml(text, edits),
    }
}

fn edit_jsonc(text: &str, edits: &[MergeEdit]) -> Result<String, String> {
    let base = if text.trim().is_empty() { "{}" } else { text };
    let root = CstRootNode::parse(base, &ParseOptions::default())
        .map_err(|e| format!("invalid JSON: {e}"))?;
    let obj = root
        .object_value_or_create()
        .ok_or("expected a JSON object at the top level")?;
    for edit in edits {
        match edit {
            MergeEdit::Set { path, value } => set_jsonc(&obj, path, json_to_cst(value))?,
            MergeEdit::Remove { path } => remove_jsonc(&obj, path),
        }
    }
    Ok(root.to_string())
}

fn set_jsonc(obj: &CstObject, path: &[String], value: CstInputValue) -> Result<(), String> {
    let (last, parents) = path.split_last().ok_or("empty key path")?;
    let mut cur = obj.clone();
    for (i, key) in parents.iter().enumerate() {
        cur = cur
            .object_value_or_create(key)
            .ok_or_else(|| format!("{} is not an object", display_path(&path[..=i])))?;
    }
    match cur.get(last) {
        Some(prop) => prop.set_value(value),
        None => {
            cur.append(last, value);
        }
    }
    Ok(())
}

fn remove_jsonc(obj: &CstObject, path: &[String]) {
    let Some((last, parents)) = path.split_last() else {
        return;
    };
    let mut cur = Some(obj.clone());
    for key in parents {
        cur = cur.and_then(|c| c.object_value(key));
    }
    if let Some(prop) = cur.and_then(|c| c.get(last)) {
        prop.remove();
    }
}

fn json_to_cst(value: &Value) -> CstInputValue {
    match value {
        Value::Null => CstInputValue::Null,
        Value::Bool(b) => CstInputValue::Bool(*b),
        Value::Number(n) => CstInputValue::Number(n.to_string()),
        Value::String(s) => CstInputValue::String(s.clone()),
        Value::Array(items) => CstInputValue::Array(items.iter().map(json_to_cst).collect()),
        Value::Object(map) => CstInputValue::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), json_to_cst(v)))
                .collect(),
        ),
    }
}

fn edit_toml(text: &str, edits: &[MergeEdit]) -> Result<String, String> {
    let mut doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| format!("invalid TOML: {e}"))?;
    for edit in edits {
        match edit {
            MergeEdit::Set { path, value } => set_toml(doc.as_table_mut(), path, value)?,
            MergeEdit::Remove { path } => remove_toml(doc.as_table_mut(), path),
        }
    }
    Ok(doc.to_string())
}

fn set_toml(table: &mut dyn TableLike, path: &[String], value: &Value) -> Result<(), String> {
    let (key, rest) = path.split_first().ok_or("empty key path")?;
    if rest.is_empty() {
        let mut new_item = json_to_toml_item(value)?;
        if let Some(existing) = table.get_mut(key) {
            // Keep the key's formatting (prefix comments, spacing) and the old
            // value's inline decor around the new value.
            if let (Some(old_decor), Some(new_value)) = (
                existing.as_value().map(|v| v.decor().clone()),
                new_item.as_value_mut(),
            ) {
                *new_value.decor_mut() = old_decor;
            }
            *existing = new_item;
        } else {
            table.insert(key, new_item);
        }
        return Ok(());
    }
    let item = table.entry(key).or_insert_with(|| {
        let mut table = Table::new();
        table.set_implicit(true);
        Item::Table(table)
    });
    let nested = item
        .as_table_like_mut()
        .ok_or_else(|| format!("{key} is not a table"))?;
    set_toml(nested, rest, value)
}

fn remove_toml(table: &mut dyn TableLike, path: &[String]) {
    let Some((key, rest)) = path.split_first() else {
        return;
    };
    if rest.is_empty() {
        table.remove(key);
        return;
    }
    if let Some(item) = table.get_mut(key)
        && let Some(nested) = item.as_table_like_mut()
    {
        remove_toml(nested, rest);
    }
}

fn json_to_toml_item(value: &Value) -> Result<Item, String> {
    Ok(Item::Value(json_to_toml_value(value)?))
}

fn json_to_toml_value(value: &Value) -> Result<TomlValue, String> {
    Ok(match value {
        Value::Null => return Err("null is not supported in TOML".into()),
        Value::Bool(b) => TomlValue::from(*b),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                TomlValue::from(i)
            } else if let Some(f) = n.as_f64() {
                TomlValue::from(f)
            } else {
                return Err(format!("number {n} is not supported in TOML"));
            }
        }
        Value::String(s) => TomlValue::from(s.clone()),
        Value::Array(items) => {
            let mut array = Array::new();
            for item in items {
                array.push(json_to_toml_value(item)?);
            }
            TomlValue::Array(array)
        }
        Value::Object(map) => {
            let mut table = InlineTable::new();
            for (k, v) in map {
                table.insert(k.clone(), json_to_toml_value(v)?);
            }
            TomlValue::InlineTable(table)
        }
    })
}

fn edit_yaml(text: &str, edits: &[MergeEdit]) -> Result<String, String> {
    let file: YamlFile = text
        .parse()
        .map_err(|e: yaml_edit::YamlError| format!("invalid YAML: {e}"))?;
    let doc = file.ensure_document();
    for edit in edits {
        match edit {
            MergeEdit::Set { path, value } => set_yaml(&doc, path, value)?,
            MergeEdit::Remove { path } => remove_yaml(&doc, path),
        }
    }
    Ok(file.to_string())
}

fn set_yaml(doc: &YamlDocument, path: &[String], value: &Value) -> Result<(), String> {
    let (last, parents) = path.split_last().ok_or("empty key path")?;
    let yaml = json_to_yaml(value)?;
    if parents.is_empty() {
        if !doc.set(last.as_str(), yaml) {
            return Err("expected a YAML mapping at the top level".into());
        }
        return Ok(());
    }
    let mut current = doc
        .as_mapping()
        .ok_or("expected a YAML mapping at the top level")?;
    for (i, key) in parents.iter().enumerate() {
        if !current.contains_key(key.as_str()) {
            current.set(key.as_str(), empty_yaml_mapping());
        }
        current = current
            .get_mapping(key.as_str())
            .ok_or_else(|| format!("{} is not a mapping", display_path(&path[..=i])))?;
    }
    current.set(last.as_str(), yaml);
    Ok(())
}

fn empty_yaml_mapping() -> YamlValue {
    // Parsing a tiny block mapping gives a block-style node; keep only an
    // empty mapping value by starting from a mapping with no entries.
    YamlValue::from_mapping(BTreeMap::new())
}

fn remove_yaml(doc: &YamlDocument, path: &[String]) {
    let Some((last, parents)) = path.split_last() else {
        return;
    };
    let Some(root) = doc.as_mapping() else {
        return;
    };
    let mut current = root;
    for key in parents {
        let Some(next) = current.get_mapping(key.as_str()) else {
            return;
        };
        current = next;
    }
    current.remove(last.as_str());
}

fn json_to_yaml(value: &Value) -> Result<YamlValue, String> {
    let yaml = serde_yaml_ng::to_string(value).map_err(|e| format!("encode YAML: {e}"))?;
    YamlValue::parse_raw(&yaml).map_err(|e| format!("encode YAML: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn path(keys: &[&str]) -> Vec<String> {
        keys.iter().map(|s| s.to_string()).collect()
    }

    fn set(keys: &[&str], value: Value) -> MergeEdit {
        MergeEdit::Set {
            path: path(keys),
            value,
        }
    }

    fn remove(keys: &[&str]) -> MergeEdit {
        MergeEdit::Remove { path: path(keys) }
    }

    #[test]
    fn jsonc_edits_preserve_comments_and_unrelated_keys() {
        let text =
            "{\n  // keep\n  \"theme\": \"dark\",\n  \"env\": {\n    \"A\": \"1\",\n  },\n}\n";
        let out = apply_edits(
            text,
            MergeFormat::Jsonc,
            &[
                set(&["env", "A"], json!("2")),
                set(&["env", "B"], json!("new")),
                set(&["model"], json!("m")),
            ],
        )
        .unwrap();
        assert!(out.contains("// keep"), "{out}");
        assert!(out.contains("\"theme\": \"dark\""), "{out}");
        let doc = parse_doc(&out, MergeFormat::Jsonc).unwrap();
        assert_eq!(get_path(&doc, &path(&["env", "A"])), Some(json!("2")));
        assert_eq!(get_path(&doc, &path(&["env", "B"])), Some(json!("new")));
        assert_eq!(get_path(&doc, &path(&["model"])), Some(json!("m")));
        assert_eq!(get_path(&doc, &path(&["theme"])), Some(json!("dark")));
    }

    #[test]
    fn jsonc_creates_file_and_removes_keys() {
        let out = apply_edits(
            "",
            MergeFormat::Jsonc,
            &[
                set(&["env", "A"], json!("1")),
                set(&["env", "B"], json!("2")),
            ],
        )
        .unwrap();
        let doc = parse_doc(&out, MergeFormat::Jsonc).unwrap();
        assert_eq!(get_path(&doc, &path(&["env", "B"])), Some(json!("2")));
        let pruned = apply_edits(&out, MergeFormat::Jsonc, &[remove(&["env", "A"])]).unwrap();
        let doc = parse_doc(&pruned, MergeFormat::Jsonc).unwrap();
        assert_eq!(get_path(&doc, &path(&["env", "A"])), None);
        assert_eq!(get_path(&doc, &path(&["env", "B"])), Some(json!("2")));
        assert!(!is_empty(&pruned, MergeFormat::Jsonc));
        let empty = apply_edits(
            &out,
            MergeFormat::Jsonc,
            &[remove(&["env", "A"]), remove(&["env", "B"])],
        )
        .unwrap();
        assert!(is_empty(&empty, MergeFormat::Jsonc), "{empty}");
    }

    #[test]
    fn toml_edits_preserve_comments_and_other_tables() {
        let text = "# top\nmodel = \"old\"\n\n[other]\nkeep = true\n";
        let out = apply_edits(
            text,
            MergeFormat::Toml,
            &[
                set(&["model"], json!("new")),
                set(&["model_providers", "p", "name"], json!("P")),
                set(&["model_providers", "p", "wire_api"], json!("responses")),
            ],
        )
        .unwrap();
        assert!(out.contains("# top"), "{out}");
        assert!(out.contains("keep = true"), "{out}");
        let doc = parse_doc(&out, MergeFormat::Toml).unwrap();
        assert_eq!(get_path(&doc, &path(&["model"])), Some(json!("new")));
        assert_eq!(
            get_path(&doc, &path(&["model_providers", "p", "name"])),
            Some(json!("P"))
        );
        assert_eq!(get_path(&doc, &path(&["other", "keep"])), Some(json!(true)));

        let pruned = apply_edits(
            &out,
            MergeFormat::Toml,
            &[remove(&["model_providers", "p", "name"])],
        )
        .unwrap();
        let doc = parse_doc(&pruned, MergeFormat::Toml).unwrap();
        assert_eq!(
            get_path(&doc, &path(&["model_providers", "p", "name"])),
            None
        );
        assert_eq!(
            get_path(&doc, &path(&["model_providers", "p", "wire_api"])),
            Some(json!("responses"))
        );
    }

    #[test]
    fn yaml_edits_preserve_comments_and_other_keys() {
        let text = "# top\nmodel:\n  provider: openrouter # inline\n  default: old\nother: 1\n";
        let out = apply_edits(
            text,
            MergeFormat::Yaml,
            &[
                set(&["model", "provider"], json!("custom")),
                set(&["model", "base_url"], json!("https://x")),
                set(&["model", "default"], json!("new")),
                set(&["nested", "deep", "value"], json!(true)),
            ],
        )
        .unwrap();
        assert!(out.contains("# top"), "{out}");
        assert!(out.contains("# inline"), "{out}");
        let doc = parse_doc(&out, MergeFormat::Yaml).unwrap();
        assert_eq!(
            get_path(&doc, &path(&["model", "provider"])),
            Some(json!("custom"))
        );
        assert_eq!(
            get_path(&doc, &path(&["model", "base_url"])),
            Some(json!("https://x"))
        );
        assert_eq!(
            get_path(&doc, &path(&["model", "default"])),
            Some(json!("new"))
        );
        assert_eq!(get_path(&doc, &path(&["other"])), Some(json!(1)));
        assert_eq!(
            get_path(&doc, &path(&["nested", "deep", "value"])),
            Some(json!(true))
        );
        let pruned =
            apply_edits(&out, MergeFormat::Yaml, &[remove(&["model", "base_url"])]).unwrap();
        let doc = parse_doc(&pruned, MergeFormat::Yaml).unwrap();
        assert_eq!(get_path(&doc, &path(&["model", "base_url"])), None);
        assert_eq!(
            get_path(&doc, &path(&["model", "provider"])),
            Some(json!("custom"))
        );
    }

    #[test]
    fn yaml_creates_from_empty() {
        let out = apply_edits(
            "",
            MergeFormat::Yaml,
            &[
                set(&["model", "provider"], json!("custom")),
                set(&["model", "base_url"], json!("https://x")),
            ],
        )
        .unwrap();
        let doc = parse_doc(&out, MergeFormat::Yaml).unwrap();
        assert_eq!(
            get_path(&doc, &path(&["model", "provider"])),
            Some(json!("custom"))
        );
        assert_eq!(
            get_path(&doc, &path(&["model", "base_url"])),
            Some(json!("https://x"))
        );
    }

    #[test]
    fn non_objects_are_rejected() {
        assert!(parse_doc("[1, 2]", MergeFormat::Jsonc).is_err());
        assert!(parse_doc("- a\n", MergeFormat::Yaml).is_err());
        assert!(parse_doc("model = \"\"\n", MergeFormat::Toml).is_ok());
    }

    #[test]
    fn hashes_are_key_order_independent() {
        let a = json!({"a": 1, "b": {"c": [1, 2]}});
        let b = json!({"b": {"c": [1, 2]}, "a": 1});
        assert_eq!(value_hash(&a), value_hash(&b));
        assert_ne!(
            value_hash(&a),
            value_hash(&json!({"a": 2, "b": {"c": [1, 2]}}))
        );
    }
}
