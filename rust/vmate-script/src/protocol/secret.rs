use std::cell::RefCell;
use std::rc::{Rc, Weak};

use mlua::{Error, Lua, MetaMethod, Result, Table, UserData, UserDataMethods, Value};

// Both the vault and an expanded form allocate outside Luau's heap limit.
const MAX_BYTES: usize = 8 << 20;

#[derive(Default)]
struct Secrets {
    values: Vec<String>,
    bytes: usize,
}

#[derive(Default, Clone)]
pub(super) struct Vault(Rc<RefCell<Secrets>>);

pub struct SecretHandle {
    owner: Weak<RefCell<Secrets>>,
    id: usize,
}

impl UserData for SecretHandle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::ToString, |_, _, ()| Ok("<secret>"));
        for method in [MetaMethod::Concat, MetaMethod::Index] {
            methods.add_meta_function(method, |_, (): ()| -> Result<()> {
                Err(Error::runtime("opaque secret"))
            });
        }
    }
}

impl Vault {
    pub(super) fn seal(&self, text: String) -> Result<SecretHandle> {
        let mut secrets = self.0.borrow_mut();
        let bytes = secrets.bytes + text.len() + size_of::<String>();
        if bytes > MAX_BYTES {
            return Err(Error::runtime("secret vault full"));
        }
        let id = secrets.values.len();
        secrets.bytes = bytes;
        secrets.values.push(text);
        Ok(SecretHandle {
            owner: Rc::downgrade(&self.0),
            id,
        })
    }

    pub(super) fn resolve(&self, value: Value) -> Result<String> {
        let invalid = || Error::runtime("expected a secret from this run");
        let handle = value
            .as_userdata()
            .ok_or_else(invalid)?
            .borrow::<SecretHandle>()?;
        if !handle.owner.ptr_eq(&Rc::downgrade(&self.0)) {
            return Err(invalid());
        }
        self.0
            .borrow()
            .values
            .get(handle.id)
            .cloned()
            .ok_or_else(invalid)
    }
}

pub(super) fn sequence(value: Value) -> Result<Table> {
    let Value::Table(table) = value else {
        return Err(Error::runtime("expected a sequence"));
    };
    let len = table.raw_len();
    let mut count = 0;
    table.for_each(|key: Value, _: Value| {
        if !matches!(key, Value::Integer(i) if i > 0 && i as usize <= len) {
            return Err(Error::runtime("invalid sequence index"));
        }
        count += 1;
        Ok(())
    })?;
    if count != len {
        return Err(Error::runtime("sparse sequence"));
    }
    Ok(table)
}

pub(super) fn string(value: Value) -> Result<String> {
    match value {
        Value::String(s) => Ok(s.to_str()?.to_owned()),
        _ => Err(Error::runtime("expected a string")),
    }
}

pub(super) fn resolve_form(
    _lua: &Lua,
    value: Value,
    vault: &Vault,
) -> Result<Vec<(String, String)>> {
    let mut bytes = 0;
    let mut form = Vec::new();
    for pair in sequence(value)?.sequence_values::<Value>() {
        let pair = sequence(pair?)?;
        if pair.raw_len() != 2 {
            return Err(Error::runtime("expected a form pair"));
        }
        let name = string(pair.raw_get(1)?)?;
        let value = match pair.raw_get::<Value>(2)? {
            Value::String(s) => s.to_str()?.to_owned(),
            Value::Integer(i) => i.to_string(),
            Value::Number(0.0) => "0".to_owned(),
            Value::Number(n) if n.is_finite() => n.to_string(),
            Value::Boolean(b) => b.to_string(),
            handle @ Value::UserData(_) => vault.resolve(handle)?,
            _ => return Err(Error::runtime("invalid form value")),
        };
        bytes += name.len() + value.len() + size_of::<(String, String)>();
        if bytes > MAX_BYTES {
            return Err(Error::runtime("form exceeds size limit"));
        }
        form.push((name, value));
    }
    Ok(form)
}
