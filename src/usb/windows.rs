//! O receptor no Windows, pela interface HID que o sistema já traz.

use super::Formato;
use crate::protocolo as p;
use crate::win::*;
use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering};

const LER_E_ESCREVER: u32 = 0xC000_0000;
const DIVIDIR: u32 = 3;
const JA_EXISTE: u32 = 3;
const SOBREPOSTO: u32 = 0x4000_0000;
const INCOMPLETO: i32 = 996;
const A_CAMINHO: i32 = 997;

fn abrir(caminho: &Path, acesso: u32, dividir: u32, modo: u32) -> io::Result<Dono> {
    let nome = largo(caminho);
    certo(unsafe { CreateFileW(nome.as_ptr(), acesso, dividir, 0, JA_EXISTE, modo, 0) }).map(Dono)
}

/// Os aparelhos HID ligados ao computador.
pub fn caminhos() -> Vec<PathBuf> {
    const PRESENTES_COM_INTERFACE: u32 = 0x12;
    let mut achados = vec![];
    unsafe {
        let mut guid = Guid::default();
        HidD_GetHidGuid(&mut guid);
        let Ok(lista) = certo(SetupDiGetClassDevsW(&guid, 0, 0, PRESENTES_COM_INTERFACE)) else { return achados };
        let mut i = Interface { tamanho: size_of::<Interface>() as u32, ..Interface::default() };
        let mut n = 0;
        while SetupDiEnumDeviceInterfaces(lista, 0, &guid, n, &mut i) != 0 {
            n += 1;
            let mut precisa = 0;
            SetupDiGetDeviceInterfaceDetailW(lista, &i, null_mut(), 0, &mut precisa, 0);
            if precisa < 8 {
                continue;
            }
            let mut b = vec![0u32; precisa.div_ceil(4) as usize];
            b[0] = 8; // o tamanho da parte fixa, em 64 bits
            if SetupDiGetDeviceInterfaceDetailW(lista, &i, b.as_mut_ptr(), precisa, null_mut(), 0) == 0 {
                continue;
            }
            let texto = std::slice::from_raw_parts(b.as_ptr().cast::<u16>().add(2), precisa as usize / 2 - 2);
            let fim = texto.iter().position(|c| *c == 0).unwrap_or(texto.len());
            achados.push(OsString::from_wide(&texto[..fim]).into());
        }
        SetupDiDestroyDeviceInfoList(lista);
    }
    achados.sort();
    achados
}

/// O formato das mensagens, se for a interface procurada.
fn formato(caminho: &Path, fabricante: u16, produto: u16, pagina: u16) -> Option<Formato> {
    const SAIDA: u32 = 1;
    const DEU_CERTO: i32 = 0x0011_0000;
    // Sem pedir leitura nem escrita, abre até o que outro programa estiver usando.
    let h = abrir(caminho, 0, DIVIDIR, 0).ok()?;
    unsafe {
        let mut a = Atributos { tamanho: size_of::<Atributos>() as u32, ..Atributos::default() };
        if HidD_GetAttributes(h.0, &mut a) == 0 || (a.fabricante, a.produto) != (fabricante, produto) {
            return None;
        }
        let mut dados = 0;
        if HidD_GetPreparsedData(h.0, &mut dados) == 0 {
            return None;
        }
        let mut c = Capacidades::default();
        let leu = HidP_GetCaps(dados, &mut c) == DEU_CERTO;
        let mut valores = vec![Valor { pagina: 0, relatorio: 0, resto: [0; 69] }; c.da_saida[1].max(1) as usize];
        let mut n = valores.len() as u16;
        let tem_valor = leu && c.da_saida[1] > 0
            && HidP_GetValueCaps(SAIDA, valores.as_mut_ptr(), &mut n, dados) == DEU_CERTO && n > 0;
        HidD_FreePreparsedData(dados);
        (leu && c.pagina == pagina && c.entrada > 0 && c.saida > 0).then(|| Formato {
            // O Windows sempre põe o número na frente, mesmo que seja zero.
            entrada_numerada: true,
            id_saida: if tem_valor { valores[0].relatorio } else { 0 },
            bytes_saida: c.saida as usize - 1,
        })
    }
}

/// O caminho e o formato de um aparelho HID.
pub fn procurar(fabricante: u16, produto: u16, pagina: u16) -> Option<(PathBuf, Formato)> {
    let marca = format!("vid_{fabricante:04x}&pid_{produto:04x}");
    caminhos().into_iter()
        .filter(|c| c.to_string_lossy().to_lowercase().contains(&marca))
        .find_map(|c| formato(&c, fabricante, produto, pagina).map(|f| (c, f)))
}

/// O receptor encaixado neste computador.
pub fn achar() -> Option<(PathBuf, Formato)> {
    procurar(p::FABRICANTE as u16, p::PRODUTO as u16, p::PAGINA_DE_USO as u16)
}

/// Uma leitura ou escrita a caminho. O Windows guarda o endereço dos dois.
struct Pedido {
    o: Sobreposto,
    b: Vec<u8>,
}

/// Um receptor aberto. Há sempre uma leitura pedida.
pub struct Porta {
    leitura: Box<Pedido>,
    avisa: Dono,
    avisa_escrita: Dono,
    formato: Formato,
    lendo: bool,
    h: Dono,
}

impl Porta {
    pub fn abrir(caminho: &Path, formato: Formato) -> io::Result<Self> {
        Porta::de(abrir(caminho, LER_E_ESCREVER, DIVIDIR, SOBREPOSTO)?, formato)
    }

    fn de(h: Dono, formato: Formato) -> io::Result<Self> {
        let evento = || certo(unsafe { CreateEventW(0, 1, 0, null()) }).map(Dono);
        let mut porta = Porta {
            leitura: Box::new(Pedido { o: Sobreposto::default(), b: vec![0; 1024] }),
            avisa: evento()?, avisa_escrita: evento()?, formato, lendo: false, h,
        };
        porta.pedir()?;
        Ok(porta)
    }

    /// O que esperar: liga quando chega uma mensagem ou o receptor sai.
    pub fn espera(&self) -> H {
        self.avisa.0
    }

    fn pedir(&mut self) -> io::Result<()> {
        let l = &mut *self.leitura;
        l.o = Sobreposto { evento: self.avisa.0, ..Sobreposto::default() };
        let ok = unsafe { ReadFile(self.h.0, l.b.as_mut_ptr(), l.b.len() as u32, null_mut(), &mut l.o) };
        let e = io::Error::last_os_error();
        self.lendo = ok != 0 || e.raw_os_error() == Some(A_CAMINHO);
        if self.lendo { Ok(()) } else { Err(e) }
    }

    /// Devolve uma mensagem, ou None se não houver. Erro: receptor retirado.
    pub fn ler(&mut self) -> io::Result<Option<Vec<u8>>> {
        if !self.lendo {
            self.pedir()?;
        }
        let mut n = 0;
        if unsafe { GetOverlappedResult(self.h.0, &mut self.leitura.o, &mut n, 0) } == 0 {
            let e = io::Error::last_os_error();
            if e.raw_os_error() == Some(INCOMPLETO) {
                return Ok(None);
            }
            self.lendo = false;
            return Err(e);
        }
        self.lendo = false;
        let inicio = self.formato.entrada_numerada as usize;
        let dados = self.leitura.b[..n as usize].get(inicio..).unwrap_or(&[]).to_vec();
        // Se este pedido falhar, a próxima leitura tenta de novo e conta o erro.
        if self.pedir().is_err() {
            return if dados.is_empty() { Err(io::ErrorKind::UnexpectedEof.into()) } else { Ok(Some(dados)) };
        }
        Ok(Some(dados))
    }

    pub fn escrever(&mut self, dados: &[u8]) -> io::Result<()> {
        let mut b = vec![self.formato.id_saida];
        b.extend(dados);
        b.resize(1 + self.formato.bytes_saida.max(dados.len()), 0);
        let mut o = Sobreposto { evento: self.avisa_escrita.0, ..Sobreposto::default() };
        let mut n = 0;
        unsafe {
            if WriteFile(self.h.0, b.as_ptr(), b.len() as u32, null_mut(), &mut o) == 0 {
                let e = io::Error::last_os_error();
                if e.raw_os_error() != Some(A_CAMINHO) {
                    return Err(e);
                }
                // Um receptor travado não pode travar os efeitos.
                if WaitForSingleObject(o.evento, 200) != 0 {
                    CancelIoEx(self.h.0, &mut o);
                }
            }
            match GetOverlappedResult(self.h.0, &mut o, &mut n, 1) {
                0 => Err(io::Error::last_os_error()),
                _ => Ok(()),
            }
        }
    }
}

impl Drop for Porta {
    fn drop(&mut self) {
        if self.lendo {
            // O Windows não pode escrever na memória depois de ela ser devolvida.
            let mut n = 0;
            unsafe {
                CancelIoEx(self.h.0, &mut self.leitura.o);
                GetOverlappedResult(self.h.0, &mut self.leitura.o, &mut n, 1);
            }
        }
    }
}

/// O outro lado de uma porta de mentira.
pub struct Ponta(Dono);

impl Ponta {
    /// Fila cheia: a mensagem se perde, como numa falha de rádio.
    pub fn enviar(&self, dados: &[u8]) {
        let mut n = 0;
        unsafe { WriteFile(self.0 .0, dados.as_ptr(), dados.len() as u32, &mut n, null_mut()) };
    }

    pub fn receber(&self, b: &mut [u8]) -> Option<usize> {
        let (mut n, mut total) = (0, 0);
        unsafe {
            let tem = PeekNamedPipe(self.0 .0, null_mut(), 0, null_mut(), &mut total, null_mut()) != 0 && total > 0;
            (tem && ReadFile(self.0 .0, b.as_mut_ptr(), b.len() as u32, &mut n, null_mut()) != 0).then_some(n as usize)
        }
    }
}

/// Uma porta sem aparelho e o lado de quem finge ser um.
pub fn par(formato: Formato) -> io::Result<(Ponta, Porta)> {
    const OS_DOIS_SENTIDOS_E_UNICO: u32 = 3 | 0x0008_0000;
    const MENSAGENS_SEM_ESPERAR_SO_DAQUI: u32 = 4 | 2 | 1 | 8;
    const LER_MENSAGENS: u32 = 2;
    static FEITAS: AtomicU32 = AtomicU32::new(0);
    let n = FEITAS.fetch_add(1, Ordering::Relaxed);
    let nome = format!(r"\\.\pipe\h100-{}-{n}", std::process::id());
    let texto = largo(&nome);
    unsafe {
        let lado = Dono(certo(CreateNamedPipeW(
            texto.as_ptr(), OS_DOIS_SENTIDOS_E_UNICO, MENSAGENS_SEM_ESPERAR_SO_DAQUI, 1, 4096, 4096, 0, 0,
        ))?);
        let outro = abrir(Path::new(&nome), LER_E_ESCREVER, 0, SOBREPOSTO)?;
        if SetNamedPipeHandleState(outro.0, &LER_MENSAGENS, 0, 0) == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok((Ponta(lado), Porta::de(outro, formato)?))
    }
}
