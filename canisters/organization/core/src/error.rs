//! Errors returned by the domain core.

use std::fmt;

#[derive(Debug, PartialEq)]
pub enum CoreError {
    /// The caller's grants do not allow this action. Always audited.
    Denied(String),
    /// The record does not exist, or the caller may not know it exists.
    NotFound(String),
    /// The request breaks a business rule; the message is safe to show the user.
    Invalid(String),
    /// A database error. Details stay in the canister.
    Db(String),
}

pub type CoreResult<T> = Result<T, CoreError>;

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CoreError::Denied(m) => write!(f, "denied: {m}"),
            CoreError::NotFound(m) => write!(f, "not found: {m}"),
            CoreError::Invalid(m) => write!(f, "invalid: {m}"),
            CoreError::Db(m) => write!(f, "database error: {m}"),
        }
    }
}

impl std::error::Error for CoreError {}

impl From<rusqlite::Error> for CoreError {
    fn from(e: rusqlite::Error) -> Self {
        CoreError::Db(e.to_string())
    }
}
