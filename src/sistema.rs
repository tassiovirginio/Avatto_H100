//! O pouco que a biblioteca padrão do Rust não oferece: memória compartilhada, espera em
//! vários arquivos e envio de arquivos por soquete. É o único lugar com código `unsafe`.
//! As estruturas seguem o Linux de 64 bits.

use std::ffi::{c_int, c_uint, c_ulong, c_void};
use std::fs::File;
use std::io::{self, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::net::UnixStream;
use std::ptr::null_mut;

#[cfg(not(all(target_os = "linux", target_pointer_width = "64", target_endian = "little")))]
compile_error!("Este programa é para Linux de 64 bits.");

#[repr(C)]
struct PollFd {
    fd: c_int,
    events: i16,
    revents: i16,
}

#[repr(C)]
struct IoVec {
    base: *mut c_void,
    len: usize,
}

#[repr(C)]
struct MsgHdr {
    name: *mut c_void,
    namelen: c_uint,
    iov: *mut IoVec,
    iovlen: usize,
    control: *mut c_void,
    controllen: usize,
    flags: c_int,
}

extern "C" {
    fn poll(fds: *mut PollFd, n: c_ulong, ms: c_int) -> c_int;
    fn memfd_create(nome: *const i8, flags: c_uint) -> c_int;
    fn mmap(p: *mut c_void, len: usize, prot: c_int, flags: c_int, fd: c_int, off: i64) -> *mut c_void;
    fn munmap(p: *mut c_void, len: usize) -> c_int;
    fn sendmsg(fd: c_int, m: *const MsgHdr, flags: c_int) -> isize;
    fn recvmsg(fd: c_int, m: *mut MsgHdr, flags: c_int) -> isize;
}

const POLLIN: i16 = 1;
const SOL_SOCKET: u64 = 1;
const SCM_RIGHTS: u64 = 1;
const MSG_DONTWAIT: c_int = 0x40;
const MSG_NOSIGNAL: c_int = 0x4000;
const MSG_CMSG_CLOEXEC: c_int = 0x4000_0000;
/// Arquivos por mensagem. O Wayland manda no máximo 28.
const MAX_FDS: usize = 28;
/// Cabeçalho (16 bytes) e arquivos, em palavras de 8 bytes para ficar alinhado.
const PALAVRAS: usize = 2 + MAX_FDS / 2;

/// Espera até algum arquivo ter dados ou o tempo acabar. Diz quais estão prontos.
pub fn esperar(fds: &[RawFd], ms: i32) -> io::Result<Vec<bool>> {
    let mut p: Vec<_> = fds.iter().map(|fd| PollFd { fd: *fd, events: POLLIN, revents: 0 }).collect();
    // SAFETY: `p` é um vetor válido com `p.len()` itens.
    if unsafe { poll(p.as_mut_ptr(), p.len() as c_ulong, ms) } < 0 {
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
    Ok(p.iter().map(|x| x.revents != 0).collect())
}

fn arquivo_na_memoria() -> io::Result<File> {
    const MFD_CLOEXEC: c_uint = 1;
    // SAFETY: o nome termina em zero; um retorno não negativo é um arquivo novo e só nosso.
    unsafe {
        let fd = memfd_create(c"h100".as_ptr().cast(), MFD_CLOEXEC);
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(File::from_raw_fd(fd))
    }
}

/// Um arquivo só na memória com este conteúdo.
pub fn arquivo_com(dados: &[u8]) -> io::Result<File> {
    let mut f = arquivo_na_memoria()?;
    f.write_all(dados)?;
    Ok(f)
}

/// Pontos de uma imagem que o compositor também enxerga.
pub struct Memoria {
    pub arquivo: File,
    p: *mut u32,
    n: usize,
}

impl Memoria {
    pub fn nova(pontos: usize) -> io::Result<Self> {
        let arquivo = arquivo_na_memoria()?;
        let n = pontos.max(1);
        arquivo.set_len(n as u64 * 4)?;
        // SAFETY: mapeia um arquivo nosso que tem exatamente esse tamanho.
        let p = unsafe { mmap(null_mut(), n * 4, 1 | 2, 1, arquivo.as_raw_fd(), 0) };
        if p as isize == -1 {
            return Err(io::Error::last_os_error());
        }
        Ok(Memoria { arquivo, p: p.cast(), n })
    }

    pub fn pontos(&mut self) -> &mut [u32] {
        // SAFETY: o mapa tem `n` pontos e vive enquanto `self` viver. O compositor só lê.
        unsafe { std::slice::from_raw_parts_mut(self.p, self.n) }
    }
}

impl Drop for Memoria {
    fn drop(&mut self) {
        // SAFETY: foi mapeado em `nova` com esse tamanho.
        unsafe { munmap(self.p.cast(), self.n * 4) };
    }
}

fn cabecalho(iov: &mut IoVec, controle: &mut [u64], bytes: usize) -> MsgHdr {
    MsgHdr {
        name: null_mut(),
        namelen: 0,
        iov,
        iovlen: 1,
        control: if bytes == 0 { null_mut() } else { controle.as_mut_ptr().cast() },
        controllen: bytes,
        flags: 0,
    }
}

/// Envia todos os bytes e, junto com o primeiro, um arquivo aberto.
pub fn enviar(s: &UnixStream, mut dados: &[u8], arquivo: Option<RawFd>) -> io::Result<()> {
    let mut controle = [0u64; 3];
    let mut bytes = 0;
    if let Some(fd) = arquivo {
        controle = [20, SOL_SOCKET | SCM_RIGHTS << 32, fd as u32 as u64];
        bytes = 24;
    }
    while !dados.is_empty() {
        let mut iov = IoVec { base: dados.as_ptr() as *mut c_void, len: dados.len() };
        let m = cabecalho(&mut iov, &mut controle, bytes);
        // SAFETY: `m` aponta para dados vivos durante a chamada, que só os lê.
        let n = unsafe { sendmsg(s.as_raw_fd(), &m, MSG_NOSIGNAL) };
        if n < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }
        dados = &dados[n as usize..];
        bytes = 0;
    }
    Ok(())
}

/// Recebe o que houver, sem esperar. Devolve quantos bytes vieram; None se nada.
pub fn receber(s: &UnixStream, b: &mut [u8], fds: &mut impl Extend<OwnedFd>) -> io::Result<Option<usize>> {
    let mut controle = [0u64; PALAVRAS];
    let mut iov = IoVec { base: b.as_mut_ptr().cast(), len: b.len() };
    let mut m = cabecalho(&mut iov, &mut controle, PALAVRAS * 8);
    // SAFETY: `m` aponta para áreas vivas com os tamanhos informados.
    let n = unsafe { recvmsg(s.as_raw_fd(), &mut m, MSG_DONTWAIT | MSG_CMSG_CLOEXEC) };
    if n < 0 {
        let e = io::Error::last_os_error();
        return match e.kind() {
            io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted => Ok(None),
            _ => Err(e),
        };
    }
    let usados = m.controllen;
    if usados >= 16 && controle[1] == SOL_SOCKET | SCM_RIGHTS << 32 {
        let quantos = (controle[0] as usize).min(usados).saturating_sub(16) / 4;
        for i in 0..quantos {
            let fd = (controle[2 + i / 2] >> (32 * (i % 2))) as u32 as RawFd;
            // SAFETY: o sistema acabou de criar este arquivo para nós.
            fds.extend([unsafe { OwnedFd::from_raw_fd(fd) }]);
        }
    }
    Ok(Some(n as usize))
}
