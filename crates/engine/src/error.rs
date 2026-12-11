use std::{fmt, io};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    Storage(String),
    Corrupt(&'static str),
    Invalid(&'static str),
    Limit(&'static str),
    Unsupported(&'static str),
    RequestConflict,
    OutcomeUnknown(String),
    NeedsRecovery,
    FullRepairRequired,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "I/O: {error}"),
            Self::Storage(error) => write!(f, "storage: {error}"),
            Self::Corrupt(reason) => write!(f, "corrupt store: {reason}"),
            Self::Invalid(reason) => write!(f, "invalid request: {reason}"),
            Self::Limit(reason) => write!(f, "limit exceeded: {reason}"),
            Self::Unsupported(reason) => write!(f, "unsupported: {reason}"),
            Self::RequestConflict => f.write_str("request ID already binds a different intent"),
            Self::OutcomeUnknown(error) => write!(
                f,
                "commit outcome unknown; reopen and retry the same request ID: {error}"
            ),
            Self::NeedsRecovery => {
                f.write_str("store handle is poisoned; close and recover before serving")
            }
            Self::FullRepairRequired => f.write_str(
                "full store repair is required; open with explicit recovery before serving",
            ),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

pub(crate) trait StorageResult<T> {
    fn storage(self) -> Result<T>;
}

impl<T, E: fmt::Display> StorageResult<T> for std::result::Result<T, E> {
    fn storage(self) -> Result<T> {
        self.map_err(|error| Error::Storage(error.to_string()))
    }
}
