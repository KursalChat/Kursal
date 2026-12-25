use serde::Serialize;
use serde_json::{Map, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeLevel {
    Minor,
    Serious,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Notice {
    pub code: &'static str,
    pub level: NoticeLevel,
    pub params: Map<String, Value>,
}

impl Notice {
    pub fn minor(code: &'static str) -> Self {
        Self::new(code, NoticeLevel::Minor)
    }

    pub fn serious(code: &'static str) -> Self {
        Self::new(code, NoticeLevel::Serious)
    }

    pub fn with(mut self, name: &str, value: impl Into<Value>) -> Self {
        self.params.insert(name.to_string(), value.into());
        self
    }

    fn new(code: &'static str, level: NoticeLevel) -> Self {
        Self {
            code,
            level,
            params: Map::new(),
        }
    }
}
