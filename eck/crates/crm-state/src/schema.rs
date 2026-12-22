//! The schema snapshot (`eck/contract/<release>/schema/metadata.json`, the answer of the standard
//! introspection query) as types the rest of the crate can ask questions of.

use std::collections::HashMap;

use serde_json::Value;

use crate::StateError;

/// The kind of a named type, as introspection says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Scalar,
    Object,
    Interface,
    Union,
    Enum,
    InputObject,
}

impl Kind {
    /// An object, an interface or a union: a type a selection set goes below.
    pub fn is_composite(self) -> bool {
        matches!(self, Kind::Object | Kind::Interface | Kind::Union)
    }

    pub fn is_abstract(self) -> bool {
        matches!(self, Kind::Interface | Kind::Union)
    }

    pub fn is_leaf(self) -> bool {
        matches!(self, Kind::Scalar | Kind::Enum)
    }
}

/// A type reference: a name with the list and non-null wrappers around it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypeRef {
    Named(String),
    List(Box<TypeRef>),
    NonNull(Box<TypeRef>),
}

impl TypeRef {
    /// The named type at the bottom.
    pub fn named(&self) -> &str {
        match self {
            TypeRef::Named(n) => n,
            TypeRef::List(t) | TypeRef::NonNull(t) => t.named(),
        }
    }

    /// The type as GraphQL writes it: `[ViewType!]`, `String!`.
    pub fn render(&self) -> String {
        match self {
            TypeRef::Named(n) => n.clone(),
            TypeRef::List(t) => format!("[{}]", t.render()),
            TypeRef::NonNull(t) => format!("{}!", t.render()),
        }
    }

    pub fn is_non_null(&self) -> bool {
        matches!(self, TypeRef::NonNull(_))
    }

    /// Without one outer `!`.
    pub fn nullable(&self) -> &TypeRef {
        match self {
            TypeRef::NonNull(t) => t,
            t => t,
        }
    }

    fn from_json(v: &Value) -> Result<TypeRef, StateError> {
        let kind = v
            .get("kind")
            .and_then(Value::as_str)
            .ok_or_else(|| StateError::Schema("a type reference without a kind".into()))?;
        match kind {
            "NON_NULL" => Ok(TypeRef::NonNull(Box::new(TypeRef::from_json(
                v.get("ofType").unwrap_or(&Value::Null),
            )?))),
            "LIST" => Ok(TypeRef::List(Box::new(TypeRef::from_json(
                v.get("ofType").unwrap_or(&Value::Null),
            )?))),
            _ => {
                let name = v.get("name").and_then(Value::as_str).ok_or_else(|| {
                    StateError::Schema("a named type reference without a name".into())
                })?;
                Ok(TypeRef::Named(name.to_string()))
            }
        }
    }
}

/// An argument of a field, or a field of an input object.
#[derive(Debug, Clone)]
pub struct InputValue {
    pub name: String,
    pub ty: TypeRef,
    /// The default, as the SDL writes it (`{first: 10}`), if there is one.
    pub default: Option<String>,
}

impl InputValue {
    /// A required argument: non-null and without a default.
    pub fn is_required(&self) -> bool {
        self.ty.is_non_null() && self.default.is_none()
    }
}

#[derive(Debug, Clone)]
pub struct Field {
    pub name: String,
    pub args: Vec<InputValue>,
    pub ty: TypeRef,
}

#[derive(Debug, Clone)]
pub struct TypeDef {
    pub name: String,
    pub kind: Kind,
    pub fields: Vec<Field>,
    pub input_fields: Vec<InputValue>,
    pub enum_values: Vec<String>,
    /// The members of a union, the implementors of an interface.
    pub possible_types: Vec<String>,
    index: HashMap<String, usize>,
}

impl TypeDef {
    pub fn field(&self, name: &str) -> Option<&Field> {
        self.index.get(name).map(|i| &self.fields[*i])
    }
}

/// The whole snapshot.
#[derive(Debug, Clone)]
pub struct Schema {
    types: HashMap<String, TypeDef>,
    pub query: String,
    pub mutation: Option<String>,
    pub subscription: Option<String>,
}

impl Schema {
    /// From the answer of the introspection query: `{"data": {"__schema": ...}}` or the `__schema`
    /// object itself.
    pub fn from_introspection(v: &Value) -> Result<Schema, StateError> {
        let s = v
            .get("data")
            .and_then(|d| d.get("__schema"))
            .or_else(|| v.get("__schema"))
            .unwrap_or(v);
        let root = |k: &str| {
            s.get(k)
                .and_then(|t| t.get("name"))
                .and_then(Value::as_str)
                .map(str::to_string)
        };
        let query = root("queryType").ok_or_else(|| StateError::Schema("no queryType".into()))?;
        let mut types = HashMap::new();
        for t in s
            .get("types")
            .and_then(Value::as_array)
            .ok_or_else(|| StateError::Schema("no types".into()))?
        {
            let name = t
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| StateError::Schema("a type without a name".into()))?
                .to_string();
            let kind = match t.get("kind").and_then(Value::as_str) {
                Some("SCALAR") => Kind::Scalar,
                Some("OBJECT") => Kind::Object,
                Some("INTERFACE") => Kind::Interface,
                Some("UNION") => Kind::Union,
                Some("ENUM") => Kind::Enum,
                Some("INPUT_OBJECT") => Kind::InputObject,
                other => return Err(StateError::Schema(format!("type {name}: kind {other:?}"))),
            };
            let input_values = |key: &str| -> Result<Vec<InputValue>, StateError> {
                let mut out = Vec::new();
                for a in t.get(key).and_then(Value::as_array).into_iter().flatten() {
                    out.push(parse_input_value(a)?);
                }
                Ok(out)
            };
            let mut fields = Vec::new();
            for f in t
                .get("fields")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let mut args = Vec::new();
                for a in f
                    .get("args")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    args.push(parse_input_value(a)?);
                }
                fields.push(Field {
                    name: f
                        .get("name")
                        .and_then(Value::as_str)
                        .ok_or_else(|| StateError::Schema("a field without a name".into()))?
                        .to_string(),
                    args,
                    ty: TypeRef::from_json(f.get("type").unwrap_or(&Value::Null))?,
                });
            }
            let index = fields
                .iter()
                .enumerate()
                .map(|(i, f)| (f.name.clone(), i))
                .collect();
            let mut possible_types = Vec::new();
            for p in t
                .get("possibleTypes")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if let Some(n) = p.get("name").and_then(Value::as_str) {
                    possible_types.push(n.to_string());
                }
            }
            let enum_values = t
                .get("enumValues")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|e| e.get("name").and_then(Value::as_str).map(str::to_string))
                .collect();
            types.insert(
                name.clone(),
                TypeDef {
                    name,
                    kind,
                    fields,
                    input_fields: input_values("inputFields")?,
                    enum_values,
                    possible_types,
                    index,
                },
            );
        }
        Ok(Schema {
            types,
            query,
            mutation: root("mutationType"),
            subscription: root("subscriptionType"),
        })
    }

    pub fn type_def(&self, name: &str) -> Option<&TypeDef> {
        self.types.get(name)
    }

    pub fn kind(&self, name: &str) -> Option<Kind> {
        self.types.get(name).map(|t| t.kind)
    }

    pub fn field(&self, type_name: &str, field: &str) -> Option<&Field> {
        self.types.get(type_name).and_then(|t| t.field(field))
    }

    pub fn query_type(&self) -> &TypeDef {
        &self.types[&self.query]
    }

    /// Whether an object of type `concrete` may stand where `condition` is asked for: the same
    /// type, or a union that has it as a member, or an interface it implements.
    pub fn applies(&self, condition: &str, concrete: &str) -> bool {
        if condition == concrete {
            return true;
        }
        match self.types.get(condition) {
            Some(t) if t.kind.is_abstract() => t.possible_types.iter().any(|p| p == concrete),
            _ => false,
        }
    }

    pub fn type_names(&self) -> impl Iterator<Item = &String> {
        self.types.keys()
    }
}

fn parse_input_value(a: &Value) -> Result<InputValue, StateError> {
    Ok(InputValue {
        name: a
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| StateError::Schema("an input value without a name".into()))?
            .to_string(),
        ty: TypeRef::from_json(a.get("type").unwrap_or(&Value::Null))?,
        default: a
            .get("defaultValue")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}
