use crate::{MAX_INTEGER, MAX_STATE_BYTES, MAX_STATE_DEPTH, ModuleErrorV1};
use serde_json::{Map, Number, Value, json};

/// The saved state of a module: a JSON object of up to 64 KiB. The declared
/// schema version travels beside it, so the object needs no version field.
#[derive(Clone, Debug, PartialEq)]
pub struct StateV1(Value);

impl Default for StateV1 {
    fn default() -> Self {
        Self(json!({}))
    }
}

impl StateV1 {
    pub fn new(value: Value) -> Self {
        Self(value)
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.get(key)
    }

    /// A whole number that is not negative.
    pub fn whole(&self, key: &str) -> Option<u64> {
        self.0.get(key)?.as_u64()
    }

    /// Any number. A float without a fraction is stored as a whole number.
    pub fn number(&self, key: &str) -> Option<f64> {
        self.0.get(key)?.as_f64()
    }

    pub fn as_value(&self) -> &Value {
        &self.0
    }

    pub fn into_value(self) -> Value {
        self.0
    }

    /// Check the limits and write numbers the way a browser save returns them.
    /// The engine calls this on every state. Returns the serialized size.
    pub fn normalize(&mut self) -> Result<usize, ModuleErrorV1> {
        let invalid = |message: String| ModuleErrorV1::new("invalid-state", message);
        let Value::Object(fields) = &mut self.0 else {
            return Err(invalid("the state must be an object".into()));
        };
        normalize(fields, 1).map_err(invalid)?;
        let size = serde_json::to_vec(&self.0)
            .map_err(|error| invalid(error.to_string()))?
            .len();
        if size > MAX_STATE_BYTES {
            return Err(invalid(format!(
                "the state has {size} bytes, the limit is {MAX_STATE_BYTES}"
            )));
        }
        Ok(size)
    }
}

fn normalize(fields: &mut Map<String, Value>, depth: usize) -> Result<(), String> {
    fields
        .values_mut()
        .try_for_each(|value| visit(value, depth))
}

fn visit(value: &mut Value, depth: usize) -> Result<(), String> {
    if (value.is_array() || value.is_object()) && depth == MAX_STATE_DEPTH {
        return Err(format!(
            "the state nests more than {MAX_STATE_DEPTH} levels"
        ));
    }
    match value {
        Value::Array(items) => items.iter_mut().try_for_each(|item| visit(item, depth + 1)),
        Value::Object(fields) => normalize(fields, depth + 1),
        Value::Number(number) => {
            *number = portable(number)
                .ok_or_else(|| format!("{number} is beyond the exact whole numbers of 53 bits"))?;
            Ok(())
        }
        _ => Ok(()),
    }
}

/// JavaScript has one number type, so 2.0 comes back as 2 and -0.0 as 0.
fn portable(number: &Number) -> Option<Number> {
    if let Some(value) = number.as_u64() {
        return (value <= MAX_INTEGER).then(|| value.into());
    }
    if let Some(value) = number.as_i64() {
        return (value.unsigned_abs() <= MAX_INTEGER).then(|| value.into());
    }
    let value = number.as_f64()?;
    if value.fract() == 0. && value.abs() <= MAX_INTEGER as f64 {
        return Some((value as i64).into());
    }
    Number::from_f64(value)
}
