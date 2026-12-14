#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Range,
    Redirect,
    Type,
    NotEmpty,
    Identity,
    Permission,
    Restore,
    Query,
    Unsupported,
    Occupied,
    Missing,
    Exists,
    Budget,
    Io,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Validate,
    Create,
    Write,
    Flush,
    Verify,
    Enumerate,
    Remove,
    Restore,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    None,
    Created,
    Possible,
    Unknown,
}
