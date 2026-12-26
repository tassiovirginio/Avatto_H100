//! Apresentador H100: usa o passador de slides H100 no Linux com Wayland e no Windows, sem
//! bibliotecas de terceiros.

pub mod app;
pub mod bandeja;
pub mod config;
pub mod controle;
#[cfg(unix)]
pub mod dbus;
pub mod desenho;
pub mod fonte;
pub mod instalar;
pub mod janela;
pub mod palco;
pub mod protocolo;
pub mod simulador;
#[cfg(unix)]
pub mod sistema;
pub mod tinta;
pub mod usb;
#[cfg(unix)]
pub mod wayland;
#[cfg(windows)]
pub mod win;

pub const APP_ID: &str = "io.h100.Apresentador";
pub const VERSAO: &str = env!("CARGO_PKG_VERSION");
