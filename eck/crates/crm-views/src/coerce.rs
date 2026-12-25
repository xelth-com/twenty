//! What GraphQL itself rejects (the first of the four forms: HTTP 400, no `data`): the variables of a mutation coerced against the
//! schema of the data file (`types`, `enums`, the arguments of each mutation). The words are the data file's (`coerce.*`); the
//! rule here is graphql-js's: required values, null in a non-null place, scalars, enum values (with its "did you mean"), unknown keys.

use serde_json::{Map, Value};

use crate::rules::{unsupported, Res, Rules, Stop};

fn inspect(v: &Value) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

fn is_uuid(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 36
        && b.iter().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => *c == b'-',
            _ => c.is_ascii_hexdigit(),
        })
}

/// graphql-js `suggestionList`: options within a threshold of the input by (optimal string alignment) distance, nearest first.
fn suggestions(input: &str, options: &[String]) -> Vec<String> {
    let threshold = (input.chars().count() as f64 * 0.4).floor() as usize + 1;
    let lower_in: Vec<char> = input.to_lowercase().chars().collect();
    let mut found: Vec<(usize, &String)> = Vec::new();
    for o in options {
        let lower_o: Vec<char> = o.to_lowercase().chars().collect();
        let d = if input == o {
            0
        } else if lower_in == lower_o {
            1
        } else {
            osa(&lower_in, &lower_o)
        };
        if d <= threshold {
            found.push((d, o));
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));
    found.into_iter().map(|(_, o)| o.clone()).take(5).collect()
}

fn osa(a: &[char], b: &[char]) -> usize {
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut v = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = v;
        }
    }
    d[a.len()][b.len()]
}

fn or_list(items: &[String]) -> String {
    let q: Vec<String> = items.iter().map(|i| format!("\"{i}\"")).collect();
    match q.len() {
        0 | 1 => q.join(""),
        2 => format!("{} or {}", q[0], q[1]),
        n => format!("{}, or {}", q[..n - 1].join(", "), q[n - 1]),
    }
}

/// Coerces `value` to `ty` (`String!`, `[X!]!`, an input type, an enum). `Ok(value)` is the value as the resolver sees it.
fn value(rules: &Rules, ty: &str, v: &Value) -> Res<Value> {
    if let Some(inner) = ty.strip_suffix('!') {
        if v.is_null() {
            return rules.refuse("coerce.null", &[("type", ty)]);
        }
        return value(rules, inner, v);
    }
    if v.is_null() {
        return Ok(Value::Null);
    }
    if let Some(inner) = ty.strip_prefix('[').and_then(|t| t.strip_suffix(']')) {
        // a list; a single value is a list of one in GraphQL, which the frontend never sends
        let Value::Array(items) = v else {
            return unsupported("not-observed", "a list expected, something else given");
        };
        let mut out = Vec::new();
        for i in items {
            out.push(value(rules, inner, i)?);
        }
        return Ok(Value::Array(out));
    }
    match ty {
        "String" => match v {
            Value::String(_) => Ok(v.clone()),
            _ => rules.refuse("coerce.string", &[("value", &inspect(v))]),
        },
        "Boolean" => match v {
            Value::Bool(_) => Ok(v.clone()),
            _ => rules.refuse("coerce.boolean", &[("value", &inspect(v))]),
        },
        "Float" => match v {
            Value::Number(_) => Ok(v.clone()),
            _ => rules.refuse("coerce.float", &[("value", &inspect(v))]),
        },
        "Int" => match v {
            Value::Number(n)
                if n.is_i64() && n.as_i64().is_some_and(|i| i.abs() <= i64::from(i32::MAX)) =>
            {
                Ok(v.clone())
            }
            Value::Number(n) if n.is_i64() => unsupported("not-observed", "an Int outside 32 bits"),
            _ => rules.refuse("coerce.int", &[("value", &inspect(v))]),
        },
        "UUID" => match v {
            Value::String(s) if is_uuid(s) => Ok(v.clone()),
            Value::String(s) => Err(rules.plain("coerce.uuid", &[("value", s)])?),
            _ => unsupported("not-observed", "a UUID variable that is not a string"),
        },
        "JSON" => Ok(v.clone()),
        name => {
            if let Some(values) = rules
                .get(&format!("enums.{name}"))
                .and_then(Value::as_array)
            {
                let options: Vec<String> = values
                    .iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect();
                let Value::String(s) = v else {
                    return unsupported("not-observed", "an enum value that is not a string");
                };
                if options.contains(s) {
                    return Ok(v.clone());
                }
                let sug = suggestions(s, &options);
                if sug.is_empty() {
                    return rules.refuse("coerce.enum", &[("value", s), ("enum", name)]);
                }
                return rules.refuse(
                    "coerce.enum-suggest",
                    &[("value", s), ("enum", name), ("list", &or_list(&sug))],
                );
            }
            let Some(fields) = rules
                .get(&format!("types.{name}"))
                .and_then(Value::as_array)
            else {
                return unsupported(
                    "not-observed",
                    format!("a type {name} the schema of the data file does not hold"),
                );
            };
            let Value::Object(obj) = v else {
                return unsupported(
                    "not-observed",
                    "an input object expected, something else given",
                );
            };
            let mut out = Map::new();
            for f in fields {
                let (Some(fname), Some(ftype)) = (
                    f.get("name").and_then(Value::as_str),
                    f.get("type").and_then(Value::as_str),
                ) else {
                    continue;
                };
                match obj.get(fname) {
                    None => {
                        if ftype.ends_with('!') {
                            return rules
                                .refuse("coerce.required", &[("name", fname), ("type", ftype)]);
                        }
                    }
                    Some(x) => {
                        out.insert(fname.to_string(), value(rules, ftype, x)?);
                    }
                }
            }
            for k in obj.keys() {
                if !fields
                    .iter()
                    .any(|f| f.get("name").and_then(Value::as_str) == Some(k))
                {
                    return rules.refuse("coerce.unknown-field", &[("name", k), ("type", name)]);
                }
            }
            Ok(Value::Object(out))
        }
    }
}

/// The arguments of a mutation, coerced: `{ <argument>: value }`. Variables the mutation does not declare are ignored.
pub fn arguments(rules: &Rules, mutation: &str, variables: &Value) -> Res<Map<String, Value>> {
    let Some(args) = rules
        .get(&format!("mutations.{mutation}.args"))
        .and_then(Value::as_array)
    else {
        return unsupported(
            "mutation-not-served",
            format!("{mutation} is not one of the mutations of the frontend"),
        );
    };
    let mut out = Map::new();
    for a in args {
        let (Some(name), Some(ty)) = (
            a.get("name").and_then(Value::as_str),
            a.get("type").and_then(Value::as_str),
        ) else {
            continue;
        };
        match variables.get(name) {
            None if ty.ends_with('!') => {
                return unsupported("not-observed", format!("the variable {name} is missing"))
            }
            None => {}
            Some(v) => {
                out.insert(name.to_string(), value(rules, ty, v)?);
            }
        }
    }
    Ok(out)
}

/// How many faults the variables have: GraphQL reports each as an error of its own.
pub fn faults(rules: &Rules, mutation: &str, variables: &Value) -> usize {
    let args = rules
        .get(&format!("mutations.{mutation}.args"))
        .and_then(Value::as_array);
    args.into_iter()
        .flatten()
        .filter_map(|a| {
            let ty = a.get("type").and_then(Value::as_str)?;
            Some(faults_of(
                rules,
                ty,
                variables.get(a.get("name")?.as_str()?)?,
            ))
        })
        .sum()
}

fn faults_of(rules: &Rules, ty: &str, v: &Value) -> usize {
    let inner = ty.strip_suffix('!').unwrap_or(ty);
    if let (Some(of), Value::Array(items)) =
        (inner.strip_prefix('[').and_then(|t| t.strip_suffix(']')), v)
    {
        return items.iter().map(|i| faults_of(rules, of, i)).sum();
    }
    let fields = rules
        .get(&format!("types.{inner}"))
        .and_then(Value::as_array);
    let (Some(fields), Value::Object(m)) = (fields, v) else {
        return usize::from(value(rules, ty, v).is_err());
    };
    let named = |k: &str| {
        fields
            .iter()
            .any(|f| f.get("name").and_then(Value::as_str) == Some(k))
    };
    let unknown = m.keys().filter(|k| !named(k)).count();
    let of_fields = fields.iter().map(|f| {
        let (Some(name), Some(ty)) = (
            f.get("name").and_then(Value::as_str),
            f.get("type").and_then(Value::as_str),
        ) else {
            return 0;
        };
        match m.get(name) {
            Some(x) => faults_of(rules, ty, x),
            None => usize::from(ty.ends_with('!')),
        }
    });
    of_fields.sum::<usize>() + unknown
}

/// Used by callers that only want the refusal of a [`Stop`].
pub fn refusal_of(stop: Stop) -> Option<crate::rules::Refusal> {
    match stop {
        Stop::Refuse(r) => Some(r),
        Stop::Unsupported(_) => None,
    }
}
