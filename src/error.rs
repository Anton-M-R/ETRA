use serde_json::{Value, json};
use std::fmt;
use std::io;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub struct Error {
    pub code: String,
    pub message: String,
    pub(crate) candidates: Vec<String>,
}

impl Error {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            candidates: vec![],
        }
    }
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new("invalid", message)
    }
    pub fn diagnostic(&self) -> Value {
        let mut row = json!({"code":self.code,"message":self.message});
        if !self.candidates.is_empty() {
            row["candidates"] = json!(self.candidates);
        }
        row
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::new("io", error.to_string())
    }
}
impl From<serde_json::Error> for Error {
    fn from(error: serde_json::Error) -> Self {
        Self::invalid(error.to_string())
    }
}

macro_rules! ensure {
    ($condition:expr, $code:expr, $($args:tt)*) => {
        if !$condition {
            return Err($crate::error::Error::new($code,format!($($args)*)));
        }
    };
}
pub(crate) use ensure;
