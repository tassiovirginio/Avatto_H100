//! O receptor no Linux, por /dev/hidraw.

use super::{ler_descritor, Formato};
use crate::protocolo as p;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::net::UnixDatagram;
use std::path::{Path, PathBuf};

const O_NONBLOCK: i32 = 0o4000;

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

/// O receptor encaixado neste computador.
pub fn achar() -> Option<(PathBuf, Formato)> {
    procurar(Path::new("/sys/class/hidraw"))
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

/// O outro lado de uma porta de mentira.
pub struct Ponta(UnixDatagram);

impl Ponta {
    /// Fila cheia: a mensagem se perde, como numa falha de rádio.
    pub fn enviar(&self, dados: &[u8]) {
        let _ = self.0.send(dados);
    }

    pub fn receber(&self, b: &mut [u8]) -> Option<usize> {
        self.0.recv(b).ok()
    }
}

/// Uma porta sem aparelho e o lado de quem finge ser um.
pub fn par(formato: Formato) -> io::Result<(Ponta, Porta)> {
    let (lado, outro) = UnixDatagram::pair()?;
    lado.set_nonblocking(true)?;
    outro.set_nonblocking(true)?;
    let arquivo = File::from(OwnedFd::from(outro));
    Ok((Ponta(lado), Porta { arquivo, formato }))
}
