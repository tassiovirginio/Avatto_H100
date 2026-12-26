//! O que o aplicativo deixa no computador: arquivos, permissões e abertura automática.

#[cfg_attr(unix, path = "instalar/linux.rs")]
#[cfg_attr(windows, path = "instalar/windows.rs")]
mod so;
pub use so::*;
