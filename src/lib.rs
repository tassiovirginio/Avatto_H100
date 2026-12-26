//! Apresentador H100: usa o passador de slides H100 no Linux com Wayland, sem bibliotecas
//! de terceiros.

pub mod app;
pub mod bandeja;
pub mod config;
pub mod controle;
pub mod dbus;
pub mod desenho;
pub mod fonte;
pub mod instalar;
pub mod janela;
pub mod palco;
pub mod protocolo;
pub mod simulador;
pub mod sistema;
pub mod tinta;
pub mod usb;
pub mod wayland;

pub const APP_ID: &str = "io.h100.Apresentador";
pub const VERSAO: &str = env!("CARGO_PKG_VERSION");
