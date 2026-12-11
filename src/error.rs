use std::fmt;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("I/O error: {0}")]
    Io(String),
    #[error("parse error at line {line}: {message}")]
    Parse { line: usize, message: String },
    #[error("invalid option: {0}")]
    InvalidOption(String),
    #[error("could not read file: {0}")]
    MissingFile(String),
    #[error("image error: {0}")]
    Image(String),
    #[error("glTF error: {0}")]
    Gltf(String),
    #[error("{0}")]
    Other(String),
}

impl Error {
    pub fn io(e: impl fmt::Display) -> Self {
        Error::Io(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;
