//! Simplifies JSON schemas, because engines and local models know only a part of the standard.

use serde_json::{Map, Value, json};

/// How many schemas one may contain. References to references can grow without a limit.
const MAX_SCHEMAS: usize = 2000;

/// The schema of an object without references. What cannot be resolved accepts anything.
pub fn simplify(schema: &Value) -> Value {
    let mut walk = Walk {
        root: schema,
        open: Vec::new(),
        left: MAX_SCHEMAS,
    };
    let mut simple = match walk.schema(schema) {
        Value::Object(simple) => simple,
        _ => Map::new(),
    };
    // Some engines refuse a tool without them.
    simple.insert("type".into(), "object".into());
    simple.entry("properties").or_insert_with(|| json!({}));
    simple.into()
}

struct Walk<'a> {
    root: &'a Value,
    /// The references that are being filled in. One of them again would never end.
    open: Vec<&'a str>,
    left: usize,
}

impl<'a> Walk<'a> {
    fn schema(&mut self, schema: &'a Value) -> Value {
        // `true` and `false` are schemas, too.
        let Value::Object(fields) = schema else {
            return schema.clone();
        };
        if self.left == 0 {
            return json!({});
        }
        self.left -= 1;

        let mut out = Map::new();
        for (key, value) in fields {
            let value = match (key.as_str(), value) {
                ("$schema" | "$id" | "$comment" | "$defs" | "definitions" | "$ref", _) => continue,
                // Names of properties can look like keywords.
                ("properties" | "patternProperties" | "dependentSchemas", Value::Object(all)) => {
                    let all = all
                        .iter()
                        .map(|(name, one)| (name.clone(), self.schema(one)));
                    Value::Object(all.collect())
                }
                ("anyOf" | "oneOf" | "allOf" | "prefixItems" | "items", Value::Array(all)) => {
                    all.iter().map(|one| self.schema(one)).collect()
                }
                (
                    "items"
                    | "additionalItems"
                    | "additionalProperties"
                    | "contains"
                    | "propertyNames"
                    | "not"
                    | "if"
                    | "then"
                    | "else",
                    one,
                ) => self.schema(one),
                _ => value.clone(),
            };
            out.insert(key.clone(), value);
        }
        // Often only there to add a description.
        if let Some(Value::Array(all)) = out.get_mut("allOf")
            && let [Value::Object(only)] = all.as_mut_slice()
        {
            let only = std::mem::take(only);
            out.remove("allOf");
            add_missing(&mut out, only);
        }
        if let Some(target) = fields.get("$ref").and_then(Value::as_str)
            && let Value::Object(target) = self.reference(target)
        {
            add_missing(&mut out, target);
        }
        out.into()
    }

    fn reference(&mut self, target: &'a str) -> Value {
        let found = target
            .strip_prefix('#')
            .and_then(|path| self.root.pointer(path));
        let Some(found) = found.filter(|_| !self.open.contains(&target)) else {
            return json!({});
        };
        self.open.push(target);
        let simple = self.schema(found);
        self.open.pop();
        simple
    }
}

fn add_missing(to: &mut Map<String, Value>, from: Map<String, Value>) {
    for (key, value) in from {
        to.entry(key).or_insert(value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_in_references() {
        let schema = json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "type": "object",
            "properties": {
                "$ref": {"type": "string"},
                "size": {"$ref": "#/$defs/Size", "description": "How large"},
                "color": {"allOf": [{"$ref": "#/$defs/Color"}], "default": "red"},
                "all": {"type": "array", "items": {"anyOf": [{"$ref": "#/$defs/Color"}, {"type": "null"}]}},
            },
            "required": ["size"],
            "additionalProperties": false,
            "$defs": {
                "Size": {"type": "integer", "description": "A size", "minimum": 1},
                "Color": {"enum": ["red", "$ref"]},
            },
        });
        let color = json!({"enum": ["red", "$ref"]});
        assert_eq!(
            simplify(&schema),
            json!({
                "type": "object",
                "properties": {
                    "$ref": {"type": "string"},
                    "size": {"type": "integer", "description": "How large", "minimum": 1},
                    "color": {"enum": ["red", "$ref"], "default": "red"},
                    "all": {"type": "array", "items": {"anyOf": [color, {"type": "null"}]}},
                },
                "required": ["size"],
                "additionalProperties": false,
            })
        );
    }

    #[test]
    fn several_schemas_in_all_of_stay() {
        let schema = json!({"type": "object", "properties": {}, "allOf": [{"a": 1}, {"b": 2}]});
        assert_eq!(simplify(&schema), schema);
    }

    #[test]
    fn what_has_no_end_accepts_anything() {
        let schema = json!({
            "properties": {
                "tree": {"$ref": "#/$defs/Tree"},
                "gone": {"$ref": "#/$defs/Gone"},
                "far": {"$ref": "https://example.com/schema"},
            },
            "$defs": {"Tree": {"type": "array", "items": {"$ref": "#/$defs/Tree"}}},
        });
        let expected = json!({
            "type": "object",
            "properties": {"tree": {"type": "array", "items": {}}, "gone": {}, "far": {}},
        });
        assert_eq!(simplify(&schema), expected);
    }

    #[test]
    fn a_small_schema_cannot_become_huge() {
        let mut defs = Map::new();
        for level in 0..40 {
            let next = json!({"$ref": format!("#/$defs/L{}", level + 1)});
            let both = json!({"properties": {"a": next, "b": next}});
            defs.insert(format!("L{level}"), both);
        }
        defs.insert("L40".into(), json!({"type": "string"}));
        let schema = json!({"$ref": "#/$defs/L0", "$defs": defs});
        assert!(simplify(&schema).to_string().len() < 100_000);
    }

    #[test]
    fn a_tool_without_parameters_has_an_empty_object() {
        let expected = json!({"type": "object", "properties": {}});
        for schema in [json!({}), json!({"type": "object"})] {
            assert_eq!(simplify(&schema), expected);
        }
    }
}
