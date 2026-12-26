//! Conversa direta com o compositor Wayland, sem a biblioteca do sistema.
//! Aqui ficam só o formato das mensagens e a contagem dos objetos.

use crate::sistema;
use std::collections::{HashMap, VecDeque};
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::{env, io};

pub type Id = u32;
pub const DISPLAY: Id = 1;

/// Que tipo de objeto cada número representa.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tipo {
    Display,
    Registro,
    Resposta,
    Compositor,
    Shm,
    Pool,
    Buffer,
    Superficie,
    Regiao,
    Assento,
    Ponteiro,
    Teclado,
    Monitor,
    WmBase,
    XdgSuperficie,
    Toplevel,
    Camadas,
    Camada,
    Copiador,
    Copia,
    TecladosVirtuais,
    TecladoVirtual,
    Janelinhas,
    Janelinha,
    Escalas,
    Escala,
    Cursores,
    Cursor,
}

pub enum Arg<'a> {
    U(u32),
    I(i32),
    S(&'a str),
    /// Um arquivo que vai junto com a mensagem.
    F(RawFd),
}

/// Uma mensagem do compositor.
pub struct Evento {
    pub de: Id,
    pub tipo: Tipo,
    pub codigo: u16,
    corpo: Vec<u8>,
    lido: usize,
}

impl Evento {
    pub fn u(&mut self) -> u32 {
        let b = self.corpo.get(self.lido..self.lido + 4);
        self.lido += 4;
        b.map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()))
    }

    pub fn i(&mut self) -> i32 {
        self.u() as i32
    }

    /// Número com casas decimais.
    pub fn f(&mut self) -> f32 {
        self.i() as f32 / 256.0
    }

    pub fn s(&mut self) -> String {
        let n = self.u() as usize;
        let b = self.corpo.get(self.lido..self.lido + n.saturating_sub(1)).unwrap_or(&[]);
        self.lido += n.next_multiple_of(4);
        String::from_utf8_lossy(b).into_owned()
    }
}

pub struct Conexao {
    soquete: UnixStream,
    saida: Vec<u8>,
    entrada: Vec<u8>,
    fds: VecDeque<OwnedFd>,
    objetos: HashMap<Id, Tipo>,
    livres: Vec<Id>,
    proximo: Id,
}

impl Conexao {
    pub fn abrir() -> io::Result<Self> {
        let nome = env::var_os("WAYLAND_DISPLAY").unwrap_or("wayland-0".into());
        // Um nome sozinho fica na pasta da sessão; um caminho completo vale como está.
        let caminho = PathBuf::from(env::var_os("XDG_RUNTIME_DIR").unwrap_or_default()).join(nome);
        Ok(Conexao {
            soquete: UnixStream::connect(caminho)?,
            saida: vec![],
            entrada: vec![],
            fds: VecDeque::new(),
            objetos: HashMap::from([(DISPLAY, Tipo::Display)]),
            livres: vec![],
            proximo: 2,
        })
    }

    pub fn fd(&self) -> RawFd {
        self.soquete.as_raw_fd()
    }

    /// Reserva um número para um objeto novo.
    pub fn novo(&mut self, tipo: Tipo) -> Id {
        let id = self.livres.pop().unwrap_or_else(|| {
            self.proximo += 1;
            self.proximo - 1
        });
        self.objetos.insert(id, tipo);
        id
    }

    pub fn pedir(&mut self, objeto: Id, codigo: u16, args: &[Arg]) -> io::Result<()> {
        let inicio = self.saida.len();
        let mut arquivo = None;
        self.saida.extend(objeto.to_le_bytes());
        self.saida.extend([0; 4]);
        for a in args {
            match a {
                Arg::U(v) => self.saida.extend(v.to_le_bytes()),
                Arg::I(v) => self.saida.extend(v.to_le_bytes()),
                Arg::S(s) => {
                    self.saida.extend((s.len() as u32 + 1).to_le_bytes());
                    self.saida.extend(s.as_bytes());
                    self.saida.resize(self.saida.len() + 4 - s.len() % 4, 0);
                }
                Arg::F(fd) => arquivo = Some(*fd),
            }
        }
        let tamanho = (self.saida.len() - inicio) as u32;
        self.saida[inicio + 4..inicio + 8].copy_from_slice(&(tamanho << 16 | codigo as u32).to_le_bytes());
        // O arquivo pode ser fechado logo depois, então vai já.
        if arquivo.is_some() {
            sistema::enviar(&self.soquete, &std::mem::take(&mut self.saida), arquivo)?;
        }
        Ok(())
    }

    pub fn enviar(&mut self) -> io::Result<()> {
        sistema::enviar(&self.soquete, &std::mem::take(&mut self.saida), None)
    }

    /// Lê tudo o que chegou. Erro: o compositor fechou ou recusou a conexão.
    pub fn receber(&mut self) -> io::Result<()> {
        let mut b = [0; 8192];
        while let Some(n) = sistema::receber(&self.soquete, &mut b, &mut self.fds)? {
            if n == 0 {
                return Err(io::Error::other("o ambiente gráfico foi encerrado"));
            }
            self.entrada.extend(&b[..n]);
        }
        Ok(())
    }

    /// Próxima mensagem já recebida por inteiro.
    pub fn proximo_evento(&mut self) -> io::Result<Option<Evento>> {
        loop {
            let Some(cab) = self.entrada.get(..8) else { return Ok(None) };
            let de = u32::from_le_bytes(cab[..4].try_into().unwrap());
            let palavra = u32::from_le_bytes(cab[4..].try_into().unwrap());
            let (tamanho, codigo) = ((palavra >> 16) as usize, palavra as u16);
            if tamanho < 8 {
                return Err(io::Error::other("mensagem inválida do ambiente gráfico"));
            }
            if self.entrada.len() < tamanho {
                return Ok(None);
            }
            let corpo = self.entrada[8..tamanho].to_vec();
            self.entrada.drain(..tamanho);
            let Some(tipo) = self.objetos.get(&de).copied() else { continue };
            let mut e = Evento { de, tipo, codigo, corpo, lido: 0 };
            match (tipo, codigo) {
                (Tipo::Display, 0) => {
                    let (objeto, erro) = (e.u(), e.u());
                    let tipo = self.objetos.get(&objeto);
                    return Err(io::Error::other(format!("Wayland recusou {tipo:?} ({erro}): {}", e.s())));
                }
                (Tipo::Display, _) => {
                    let id = e.u();
                    self.objetos.remove(&id);
                    self.livres.push(id);
                }
                // O mapa de teclas não interessa, mas o arquivo precisa ser fechado.
                (Tipo::Teclado, 0) => drop(self.fds.pop_front()),
                _ => return Ok(Some(e)),
            }
        }
    }
}
