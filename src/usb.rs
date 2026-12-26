//! Acha o receptor H100 no Linux e conversa com ele por /dev/hidraw.

use crate::protocolo as p;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

const O_NONBLOCK: i32 = 0o4000;

/// O que o descritor diz sobre a interface do fabricante.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Formato {
    pub entrada_numerada: bool,
    pub id_saida: u8,
    pub bytes_saida: usize,
}

/// Lê o descritor HID. Devolve Formato se for a interface do fabricante.
pub fn ler_descritor(desc: &[u8]) -> Option<Formato> {
    #[derive(Clone, Copy, Default)]
    struct Global {
        pagina: u32,
        relatorio: u8,
        bits: u32,
        quantidade: u32,
    }
    let mut g = Global::default();
    let mut pilha = vec![];
    let (mut nosso, mut numerado, mut id_saida, mut saida) = (false, false, 0, 0u32);
    let mut i = 0;
    while i < desc.len() {
        let cab = desc[i];
        if cab == 0xFE {
            // Item longo: só pula.
            i += 3 + *desc.get(i + 1)? as usize;
            continue;
        }
        let n = [0, 1, 2, 4][(cab & 3) as usize];
        let fim = (i + 1 + n).min(desc.len());
        let v = desc[i + 1..fim].iter().rev().fold(0u32, |v, b| v << 8 | *b as u32);
        i += 1 + n;
        match cab & 0xFC {
            0x04 => g.pagina = v,
            0x74 => g.bits = v,
            0x94 => g.quantidade = v,
            0x84 => {
                g.relatorio = v as u8;
                numerado = true;
            }
            0xA4 => pilha.push(g),
            0xB4 => g = pilha.pop().unwrap_or(g),
            0xA0 if g.pagina == p::PAGINA_DE_USO => nosso = true,
            0x90 if g.pagina == p::PAGINA_DE_USO => {
                id_saida = g.relatorio;
                saida = saida.saturating_add(g.bits.saturating_mul(g.quantidade));
            }
            _ => {}
        }
    }
    // Um relatório de verdade é pequeno; o limite protege de um descritor estragado.
    let bytes_saida = (saida as usize / 8).clamp(p::TAMANHO_SAIDA, 1024);
    nosso.then_some(Formato { entrada_numerada: numerado, id_saida, bytes_saida })
}

fn e_h100(uevent: &str) -> bool {
    let Some(id) = uevent.lines().find_map(|l| l.strip_prefix("HID_ID=")) else { return false };
    let n: Vec<_> = id.split(':').map(|x| u32::from_str_radix(x.trim(), 16).ok()).collect();
    n.len() == 3 && n[1] == Some(p::FABRICANTE) && n[2] == Some(p::PRODUTO)
}

/// Devolve o caminho e o formato do receptor. `base` é /sys/class/hidraw.
pub fn procurar(base: &Path) -> Option<(PathBuf, Formato)> {
    let mut nomes: Vec<_> = fs::read_dir(base).ok()?.flatten().map(|e| e.file_name()).collect();
    nomes.sort();
    nomes.into_iter().find_map(|nome| {
        let pasta = base.join(&nome).join("device");
        let uevent = fs::read(pasta.join("uevent")).ok()?;
        if !e_h100(&String::from_utf8_lossy(&uevent)) {
            return None;
        }
        let formato = ler_descritor(&fs::read(pasta.join("report_descriptor")).ok()?)?;
        Some((Path::new("/dev").join(nome), formato))
    })
}

/// Um receptor aberto.
pub struct Porta {
    arquivo: File,
    formato: Formato,
}

impl Porta {
    pub fn abrir(caminho: &Path, formato: Formato) -> io::Result<Self> {
        let arquivo =
            OpenOptions::new().read(true).write(true).custom_flags(O_NONBLOCK).open(caminho)?;
        Ok(Porta { arquivo, formato })
    }

    /// Usa um arquivo já aberto, em modo sem espera.
    pub fn de(fd: OwnedFd, formato: Formato) -> Self {
        Porta { arquivo: fd.into(), formato }
    }

    pub fn fd(&self) -> RawFd {
        self.arquivo.as_raw_fd()
    }

    /// Devolve uma mensagem, ou None se não houver. Erro: receptor retirado.
    pub fn ler(&mut self) -> io::Result<Option<Vec<u8>>> {
        let mut b = [0; 64];
        match self.arquivo.read(&mut b) {
            Ok(0) => Err(ErrorKind::UnexpectedEof.into()),
            Ok(n) => Ok(Some(b[self.formato.entrada_numerada as usize..n].to_vec())),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn escrever(&mut self, dados: &[u8]) -> io::Result<()> {
        let mut b = vec![self.formato.id_saida];
        b.extend(dados);
        b.resize(1 + self.formato.bytes_saida.max(dados.len()), 0);
        self.arquivo.write_all(&b)
    }
}
