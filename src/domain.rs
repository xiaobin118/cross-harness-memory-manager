//! Pure recall decisions. Keep databases, files, vaults and client formats outside.
pub(crate) mod activity;
pub(crate) mod routing;

pub(crate) enum Plan<'a> {
    Full(&'a str),
    Layered(routing::Lookup<'a>),
}
