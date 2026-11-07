use serde::Deserialize;
use serde::Serialize;
use std::borrow::Cow;
use std::cmp::Ordering;
use std::fmt;

/// Identifies a callable tool, preserving the namespace split when the model
/// provides one.
#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub struct ToolName {
    pub name: String,
    pub namespace: Option<String>,
}

impl ToolName {
    /// Concatenates the namespace and name without a separator, borrowing plain names.
    pub fn to_flat_name(&self) -> Cow<'_, str> {
        match self.namespace.as_deref() {
            Some(namespace) => {
                let mut name = String::with_capacity(namespace.len() + self.name.len());
                name.push_str(namespace);
                name.push_str(&self.name);
                Cow::Owned(name)
            }
            None => Cow::Borrowed(self.name.as_str()),
        }
    }

    pub fn new(namespace: Option<String>, name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            namespace,
        }
    }

    pub fn plain(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            namespace: None,
        }
    }

    pub fn namespaced(namespace: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            namespace: Some(namespace.into()),
        }
    }
}

impl fmt::Display for ToolName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.namespace {
            Some(namespace) => write!(f, "{namespace}{}", self.name),
            None => f.write_str(&self.name),
        }
    }
}

impl Ord for ToolName {
    fn cmp(&self, other: &Self) -> Ordering {
        let lhs = match &self.namespace {
            Some(namespace) => (namespace.as_str(), Some(self.name.as_str())),
            None => (self.name.as_str(), None),
        };
        let rhs = match &other.namespace {
            Some(namespace) => (namespace.as_str(), Some(other.name.as_str())),
            None => (other.name.as_str(), None),
        };
        lhs.cmp(&rhs)
    }
}

impl PartialOrd for ToolName {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl From<String> for ToolName {
    fn from(name: String) -> Self {
        Self::plain(name)
    }
}

impl From<&str> for ToolName {
    fn from(name: &str) -> Self {
        Self::plain(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_names_preserve_text_ownership_and_display_parity() {
        for (namespace, name, expected) in [
            (None, "exec", "exec"),
            (None, "", ""),
            (Some("functions."), "exec", "functions.exec"),
            (Some("functions"), "exec", "functionsexec"),
            (Some(""), "exec", "exec"),
            (Some("functions"), "", "functions"),
            (Some(""), "", ""),
            (Some("工具."), "执行", "工具.执行"),
            (None, "执行", "执行"),
        ] {
            let tool_name = ToolName::new(namespace.map(str::to_owned), name);
            let flat_name = tool_name.to_flat_name();
            assert_eq!(flat_name.as_ref(), expected);
            assert_eq!(flat_name.as_ref(), tool_name.to_string());
            match flat_name {
                Cow::Borrowed(value) => {
                    assert!(namespace.is_none());
                    assert_eq!(value.as_ptr(), tool_name.name.as_ptr());
                }
                Cow::Owned(_) => assert!(namespace.is_some()),
            }
        }
    }
}
