//! Conversa com o D-Bus, por onde os programas da sessão trocam mensagens. Só o necessário
//! para o ícone na bandeja.

use crate::sistema;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::time::Duration;
use std::{env, fs};

pub const CHAMADA: u8 = 1;
pub const RESPOSTA: u8 = 2;
pub const ERRO: u8 = 3;
pub const SINAL: u8 = 4;
const SEM_RESPOSTA: u8 = 1;
/// Nada do que usamos chega perto disto.
const MAIOR_MENSAGEM: usize = 1 << 20;
const MAIS_FUNDO: u8 = 32;

/// Um valor do D-Bus.
#[derive(Clone, Debug, PartialEq)]
pub enum V {
    Y(u8),
    B(bool),
    I(i32),
    U(u32),
    /// Números que só precisamos pular: tipo e bytes.
    Outro(char, Vec<u8>),
    S(String),
    /// Caminho de objeto.
    O(String),
    /// Assinatura.
    G(String),
    /// Bytes em sequência, como uma imagem.
    Bytes(Vec<u8>),
    /// Lista, com o tipo de cada item.
    Lista(String, Vec<V>),
    Grupo(Vec<V>),
    /// Nome e valor, dentro de uma lista.
    Par(Box<V>, Box<V>),
    Qualquer(Box<V>),
}

pub fn s(texto: &str) -> V {
    V::S(texto.into())
}

pub fn qualquer(v: V) -> V {
    V::Qualquer(Box::new(v))
}

/// Uma tabela de nomes e valores: `a{sv}`.
pub fn tabela<'a>(itens: impl IntoIterator<Item = (&'a str, V)>) -> V {
    let itens = itens.into_iter().map(|(n, v)| V::Par(Box::new(s(n)), Box::new(qualquer(v))));
    V::Lista("{sv}".into(), itens.collect())
}

impl V {
    pub fn tipo(&self) -> String {
        match self {
            V::Y(_) => "y".into(),
            V::B(_) => "b".into(),
            V::I(_) => "i".into(),
            V::U(_) => "u".into(),
            V::Outro(c, _) => c.to_string(),
            V::S(_) => "s".into(),
            V::O(_) => "o".into(),
            V::G(_) => "g".into(),
            V::Bytes(_) => "ay".into(),
            V::Lista(t, _) => format!("a{t}"),
            V::Grupo(g) => format!("({})", tipos(g)),
            V::Par(a, b) => format!("{{{}{}}}", a.tipo(), b.tipo()),
            V::Qualquer(_) => "v".into(),
        }
    }

    pub fn texto(&self) -> Option<&str> {
        match self {
            V::S(t) | V::O(t) | V::G(t) => Some(t),
            _ => None,
        }
    }

    pub fn inteiro(&self) -> Option<i32> {
        match self {
            V::I(n) => Some(*n),
            _ => None,
        }
    }

    pub fn itens(&self) -> &[V] {
        match self {
            V::Lista(_, i) | V::Grupo(i) => i,
            _ => &[],
        }
    }

    fn escrever(&self, b: &mut Vec<u8>) {
        match self {
            V::Y(n) => b.push(*n),
            V::B(v) => numero(b, *v as u32),
            V::I(n) => numero(b, *n as u32),
            V::U(n) => numero(b, *n),
            V::Outro(_, n) => {
                alinhar(b, n.len());
                b.extend(n);
            }
            V::S(t) | V::O(t) => {
                numero(b, t.len() as u32);
                b.extend(t.bytes());
                b.push(0);
            }
            V::G(t) => {
                b.push(t.len() as u8);
                b.extend(t.bytes());
                b.push(0);
            }
            V::Bytes(d) => {
                numero(b, d.len() as u32);
                b.extend(d);
            }
            V::Lista(t, itens) => {
                numero(b, 0);
                let tamanho = b.len() - 4;
                alinhar(b, alinhamento(t.as_bytes()[0]));
                let inicio = b.len();
                itens.iter().for_each(|i| i.escrever(b));
                let n = (b.len() - inicio) as u32;
                b[tamanho..tamanho + 4].copy_from_slice(&n.to_le_bytes());
            }
            V::Grupo(g) => {
                alinhar(b, 8);
                g.iter().for_each(|i| i.escrever(b));
            }
            V::Par(x, y) => {
                alinhar(b, 8);
                x.escrever(b);
                y.escrever(b);
            }
            V::Qualquer(v) => {
                V::G(v.tipo()).escrever(b);
                v.escrever(b);
            }
        }
    }
}

fn tipos(v: &[V]) -> String {
    v.iter().map(V::tipo).collect()
}

fn alinhar(b: &mut Vec<u8>, n: usize) {
    b.resize(b.len().next_multiple_of(n), 0);
}

fn numero(b: &mut Vec<u8>, n: u32) {
    alinhar(b, 4);
    b.extend(n.to_le_bytes());
}

fn alinhamento(t: u8) -> usize {
    match t {
        b'y' | b'g' | b'v' => 1,
        b'n' | b'q' => 2,
        b'x' | b't' | b'd' | b'(' | b'{' => 8,
        _ => 4,
    }
}

/// Separa o primeiro tipo completo do resto.
fn primeiro_tipo(t: &str) -> Option<(&str, &str)> {
    let mut abertos = 0;
    for (i, c) in t.bytes().enumerate() {
        match c {
            b'(' | b'{' => abertos += 1,
            b')' | b'}' => abertos -= 1,
            b'a' => continue,
            b'y' | b'b' | b'n' | b'q' | b'i' | b'u' | b'x' | b't' | b'd' | b'h' | b's' | b'o'
            | b'g' | b'v' => {}
            _ => return None,
        }
        if abertos < 0 {
            return None;
        }
        if abertos == 0 {
            return Some(t.split_at(i + 1));
        }
    }
    None
}

/// Lê valores de uma mensagem. None em tudo o que estiver malformado.
struct Leitor<'a> {
    b: &'a [u8],
    i: usize,
}

impl Leitor<'_> {
    fn bytes(&mut self, n: usize) -> Option<&[u8]> {
        let r = self.b.get(self.i..self.i.checked_add(n)?)?;
        self.i += n;
        Some(r)
    }

    fn alinhar(&mut self, n: usize) -> Option<()> {
        self.i = self.i.next_multiple_of(n);
        (self.i <= self.b.len()).then_some(())
    }

    fn numero(&mut self) -> Option<u32> {
        self.alinhar(4)?;
        Some(u32::from_le_bytes(self.bytes(4)?.try_into().ok()?))
    }

    fn texto(&mut self, n: usize) -> Option<String> {
        let t = String::from_utf8(self.bytes(n)?.to_vec()).ok()?;
        self.bytes(1)?;
        Some(t)
    }

    fn todos(&mut self, mut t: &str, fundo: u8) -> Option<Vec<V>> {
        let mut r = vec![];
        while !t.is_empty() {
            let (um, resto) = primeiro_tipo(t)?;
            r.push(self.valor(um, fundo)?);
            t = resto;
        }
        Some(r)
    }

    fn valor(&mut self, t: &str, fundo: u8) -> Option<V> {
        let fundo = fundo.checked_sub(1)?;
        let c = t.bytes().next()?;
        Some(match c {
            b'y' => V::Y(self.bytes(1)?[0]),
            b'b' => V::B(self.numero()? != 0),
            b'i' => V::I(self.numero()? as i32),
            b'u' => V::U(self.numero()?),
            b's' | b'o' => {
                let n = self.numero()? as usize;
                let texto = self.texto(n)?;
                if c == b's' { V::S(texto) } else { V::O(texto) }
            }
            b'g' => {
                let n = self.bytes(1)?[0] as usize;
                V::G(self.texto(n)?)
            }
            b'v' => {
                let V::G(t) = self.valor("g", fundo)? else { return None };
                let (um, resto) = primeiro_tipo(&t)?;
                if !resto.is_empty() {
                    return None;
                }
                qualquer(self.valor(um, fundo)?)
            }
            b'a' => {
                let n = self.numero()? as usize;
                let item = &t[1..];
                self.alinhar(alinhamento(item.bytes().next()?))?;
                if item == "y" {
                    return Some(V::Bytes(self.bytes(n)?.to_vec()));
                }
                let fim = self.i.checked_add(n).filter(|f| *f <= self.b.len())?;
                let mut itens = vec![];
                while self.i < fim {
                    let antes = self.i;
                    itens.push(self.valor(item, fundo)?);
                    if self.i == antes {
                        return None; // um item vazio nunca chegaria ao fim
                    }
                }
                if self.i != fim {
                    return None;
                }
                V::Lista(item.into(), itens)
            }
            b'(' | b'{' => {
                self.alinhar(8)?;
                let mut g = self.todos(&t[1..t.len() - 1], fundo)?;
                if c == b'(' {
                    return Some(V::Grupo(g));
                }
                if g.len() != 2 {
                    return None;
                }
                let y = g.pop()?;
                V::Par(Box::new(g.pop()?), Box::new(y))
            }
            _ => {
                let n = alinhamento(c);
                self.alinhar(n)?;
                V::Outro(c as char, self.bytes(n)?.to_vec())
            }
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mensagem {
    pub tipo: u8,
    pub sem_resposta: bool,
    pub serie: u32,
    /// A que mensagem esta responde.
    pub resposta_a: u32,
    pub caminho: String,
    pub interface: String,
    pub membro: String,
    pub erro: String,
    pub para: String,
    pub de: String,
    pub corpo: Vec<V>,
}

impl Mensagem {
    pub fn em_bytes(&self) -> Vec<u8> {
        let mut corpo = vec![];
        self.corpo.iter().for_each(|v| v.escrever(&mut corpo));
        let mut campos = vec![];
        let mut campo = |n, v: V| campos.push(V::Grupo(vec![V::Y(n), qualquer(v)]));
        if !self.caminho.is_empty() {
            campo(1, V::O(self.caminho.clone()));
        }
        for (n, t) in [(2, &self.interface), (3, &self.membro), (4, &self.erro), (6, &self.para),
                       (7, &self.de)] {
            if !t.is_empty() {
                campo(n, s(t));
            }
        }
        if self.resposta_a != 0 {
            campo(5, V::U(self.resposta_a));
        }
        if !self.corpo.is_empty() {
            campo(8, V::G(tipos(&self.corpo)));
        }
        let mut b = vec![b'l', self.tipo, if self.sem_resposta { SEM_RESPOSTA } else { 0 }, 1];
        numero(&mut b, corpo.len() as u32);
        numero(&mut b, self.serie);
        V::Lista("(yv)".into(), campos).escrever(&mut b);
        alinhar(&mut b, 8);
        b.extend(corpo);
        b
    }

    /// Tira a primeira mensagem de `b`. None: ainda não chegou inteira.
    pub fn tirar(b: &mut Vec<u8>) -> io::Result<Option<Mensagem>> {
        let ruim = || io::Error::other("mensagem malformada no D-Bus");
        if b.len() < 16 {
            return Ok(None);
        }
        let n = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as usize;
        let (corpo, campos) = (n(4), n(12));
        if b[0] != b'l' || corpo > MAIOR_MENSAGEM || campos > MAIOR_MENSAGEM {
            return Err(ruim());
        }
        let inicio = (16 + campos).next_multiple_of(8);
        if b.len() < inicio + corpo {
            return Ok(None);
        }
        let resto = b.split_off(inicio + corpo);
        let inteira = std::mem::replace(b, resto);
        Self::ler(&inteira, inicio).map(Some).ok_or_else(ruim)
    }

    fn ler(b: &[u8], inicio: usize) -> Option<Mensagem> {
        let mut l = Leitor { b: &b[..inicio], i: 8 };
        let mut m = Mensagem {
            tipo: b[1], sem_resposta: b[2] & SEM_RESPOSTA != 0, serie: l.numero()?,
            ..Mensagem::default()
        };
        let mut assinatura = String::new();
        for campo in l.valor("a(yv)", MAIS_FUNDO)?.itens() {
            let [V::Y(n), V::Qualquer(v)] = campo.itens() else { return None };
            let texto = || v.texto().map(String::from);
            match n {
                1 => m.caminho = texto()?,
                2 => m.interface = texto()?,
                3 => m.membro = texto()?,
                4 => m.erro = texto()?,
                5 => m.resposta_a = if let V::U(n) = **v { n } else { return None },
                6 => m.para = texto()?,
                7 => m.de = texto()?,
                8 => assinatura = texto()?,
                _ => {}
            }
        }
        m.corpo = Leitor { b: &b[inicio..], i: 0 }.todos(&assinatura, MAIS_FUNDO)?;
        Some(m)
    }
}

/// Uma ligação com o barramento da sessão.
pub struct Barramento {
    soquete: UnixStream,
    lido: Vec<u8>,
    serie: u32,
}

/// Os lugares onde o barramento pode estar, em ordem.
pub fn enderecos(lista: &str) -> Vec<SocketAddr> {
    lista.split(';').filter_map(|e| {
        let e = e.strip_prefix("unix:")?;
        e.split(',').find_map(|p| match p.split_once('=')? {
            ("path", c) => SocketAddr::from_pathname(sem_porcento(c)?).ok(),
            ("abstract", c) => SocketAddr::from_abstract_name(sem_porcento(c)?).ok(),
            _ => None,
        })
    }).collect()
}

fn sem_porcento(t: &str) -> Option<String> {
    let mut r = vec![];
    let mut b = t.bytes();
    while let Some(c) = b.next() {
        r.push(match c {
            b'%' => {
                let par = [b.next()?, b.next()?];
                u8::from_str_radix(std::str::from_utf8(&par).ok()?, 16).ok()?
            }
            _ => c,
        });
    }
    String::from_utf8(r).ok()
}

impl Barramento {
    pub fn abrir() -> io::Result<Self> {
        let lista = env::var("DBUS_SESSION_BUS_ADDRESS").ok().filter(|v| !v.is_empty())
            .or_else(|| Some(format!("unix:path={}/bus", env::var("XDG_RUNTIME_DIR").ok()?)))
            .unwrap_or_default();
        let mut soquete = enderecos(&lista).iter()
            .find_map(|e| UnixStream::connect_addr(e).ok())
            .ok_or(io::Error::from(io::ErrorKind::NotFound))?;
        soquete.set_read_timeout(Some(Duration::from_secs(1)))?;
        soquete.set_write_timeout(Some(Duration::from_secs(1)))?;
        // Apresentação: o número do usuário, escrito letra por letra em hexadecimal.
        let eu = fs::metadata("/proc/self")?.uid().to_string();
        let eu: String = eu.bytes().map(|b| format!("{b:02x}")).collect();
        soquete.write_all(format!("\0AUTH EXTERNAL {eu}\r\n").as_bytes())?;
        let mut linha = vec![];
        while !linha.ends_with(b"\n") && linha.len() < 512 {
            let mut b = [0];
            soquete.read_exact(&mut b)?;
            linha.extend(b);
        }
        if !linha.starts_with(b"OK ") {
            return Err(io::Error::other("o D-Bus recusou a entrada"));
        }
        soquete.write_all(b"BEGIN\r\n")?;
        let mut b = Barramento { soquete, lido: vec![], serie: 0 };
        b.ao_barramento("Hello", vec![])?;
        Ok(b)
    }

    pub fn fd(&self) -> RawFd {
        self.soquete.as_raw_fd()
    }

    pub fn enviar(&mut self, mut m: Mensagem) -> io::Result<u32> {
        self.serie = self.serie.wrapping_add(1).max(1);
        m.serie = self.serie;
        sistema::enviar(&self.soquete, &m.em_bytes(), None)?;
        Ok(self.serie)
    }

    /// Um pedido ao próprio barramento.
    pub fn ao_barramento(&mut self, membro: &str, corpo: Vec<V>) -> io::Result<u32> {
        self.chamar("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", membro, corpo)
    }

    pub fn chamar(&mut self, para: &str, caminho: &str, interface: &str, membro: &str, corpo: Vec<V>) -> io::Result<u32> {
        self.enviar(Mensagem {
            tipo: CHAMADA, para: para.into(), caminho: caminho.into(), interface: interface.into(),
            membro: membro.into(), corpo, ..Mensagem::default()
        })
    }

    pub fn sinal(&mut self, caminho: &str, interface: &str, membro: &str, corpo: Vec<V>) -> io::Result<u32> {
        self.enviar(Mensagem {
            tipo: SINAL, caminho: caminho.into(), interface: interface.into(),
            membro: membro.into(), corpo, ..Mensagem::default()
        })
    }

    /// Recebe o que houver, sem esperar. Erro: o barramento fechou.
    pub fn receber(&mut self) -> io::Result<Vec<Mensagem>> {
        let mut b = [0; 4096];
        while let Some(n) = sistema::receber(&self.soquete, &mut b, &mut Vec::<OwnedFd>::new())? {
            if n == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            self.lido.extend(&b[..n]);
            if n < b.len() {
                break;
            }
        }
        let mut r = vec![];
        while let Some(m) = Mensagem::tirar(&mut self.lido)? {
            r.push(m);
        }
        Ok(r)
    }
}
