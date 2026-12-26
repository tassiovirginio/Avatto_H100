//! No Windows não há o que instalar: só o "abrir junto com o computador".

use crate::win::*;
use std::ptr::null_mut;
use std::{env, io};

const CHAVE: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Onde o Gerenciador de Tarefas guarda o que a pessoa desligou por lá.
const PERMITIDOS: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const NOME: &str = "Apresentador H100";
const DO_USUARIO: isize = 0x8000_0001u32 as i32 as isize;
const LER: u32 = 0x2_0019;
const MUDAR: u32 = 0x2_0006;
const NAO_ACHOU: i32 = 2;

pub const RECEPTOR_FECHADO: &str = "O receptor não abriu";

/// O que fazer quando o receptor não abre.
pub fn ajuda_do_receptor() -> &'static str {
    "Feche o programa oficial do passador e reconecte o receptor"
}

fn resultado(codigo: i32) -> io::Result<()> {
    if codigo == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(codigo)) }
}

fn ler(chave: &str) -> Option<Vec<u8>> {
    let (chave, nome) = (largo(chave), largo(NOME));
    unsafe {
        let mut h = 0;
        resultado(RegOpenKeyExW(DO_USUARIO, chave.as_ptr(), 0, LER, &mut h)).ok()?;
        let mut n = 0;
        let mut b = vec![];
        let mut r = RegQueryValueExW(h, nome.as_ptr(), 0, null_mut(), null_mut(), &mut n);
        if r == 0 {
            b = vec![0; n as usize];
            r = RegQueryValueExW(h, nome.as_ptr(), 0, null_mut(), b.as_mut_ptr(), &mut n);
            b.truncate(n as usize);
        }
        RegCloseKey(h);
        (r == 0).then_some(b)
    }
}

fn apagar(chave: &str) -> io::Result<()> {
    let (chave, nome) = (largo(chave), largo(NOME));
    unsafe {
        let mut h = 0;
        let mut r = RegOpenKeyExW(DO_USUARIO, chave.as_ptr(), 0, MUDAR, &mut h);
        if r == 0 {
            r = RegDeleteValueW(h, nome.as_ptr());
            RegCloseKey(h);
        }
        if r == NAO_ACHOU { Ok(()) } else { resultado(r) }
    }
}

/// O comando guardado, em bytes, para o programa que está rodando agora.
fn comando() -> io::Result<Vec<u8>> {
    let mut inteiro = std::ffi::OsString::from("\"");
    inteiro.push(env::current_exe()?);
    inteiro.push("\" --fundo");
    Ok(largo(inteiro).iter().flat_map(|c| c.to_le_bytes()).collect())
}

/// Ligado de verdade: aponta para este arquivo e não foi desligado no Gerenciador de Tarefas.
pub fn autostart_ligado() -> bool {
    let desligado = || ler(PERMITIDOS).is_some_and(|b| b.first().is_some_and(|b| b & 1 != 0));
    comando().is_ok_and(|c| ler(CHAVE) == Some(c)) && !desligado()
}

pub fn mudar_autostart(ligar: bool) -> io::Result<()> {
    if !ligar {
        return apagar(CHAVE);
    }
    apagar(PERMITIDOS)?;
    let dados = comando()?;
    let (chave, nome) = (largo(CHAVE), largo(NOME));
    unsafe {
        let mut h = 0;
        resultado(RegCreateKeyExW(DO_USUARIO, chave.as_ptr(), 0, 0, 0, MUDAR, 0, &mut h, 0))?;
        let r = RegSetValueExW(h, nome.as_ptr(), 0, 1, dados.as_ptr(), dados.len() as u32);
        RegCloseKey(h);
        resultado(r)
    }
}
