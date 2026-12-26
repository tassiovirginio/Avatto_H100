//! Mensagens USB do receptor H100. Só bytes: sem tela, sem arquivo, sem relógio.
//! As regras vêm da leitura do programa oficial. Detalhes em PROTOCOLO.md.

pub const FABRICANTE: u32 = 0x0C45;
pub const PRODUTO: u32 = 0x8101;
pub const PAGINA_DE_USO: u32 = 0xFF00;

/// O receptor pergunta e o computador precisa responder.
pub const CHAMADA: u8 = 0xA5;
/// Clique longo no botão de cima.
pub const TELA_PRETA: u8 = 0xA6;

/// Botão do círculo apertado: abre o efeito.
pub const SEGURANDO: u8 = 0x01;
/// Clique duplo no botão do círculo.
pub const PROXIMO_EFEITO: u8 = 0x02;
/// O efeito continua aberto depois de soltar.
pub const FIXAR: u8 = 0x08;
pub const BATERIA_FRACA: u8 = 0x10;
/// O passador confirma que já vibrou.
pub const VIBROU: u8 = 0x20;
pub const AUMENTAR: u8 = 0x40;
pub const DIMINUIR: u8 = 0x80;

pub const TAMANHO_ENTRADA: usize = 9;
pub const TAMANHO_SAIDA: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entrada {
    pub tipo: u8,
    pub botoes: u8,
    /// Guardado pelo programa oficial, significado desconhecido.
    pub valor: u8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Saida {
    pub vibrar: bool,
    pub alarme: bool,
    pub efeito: u8,
    pub fixo: bool,
    pub minutos: u8,
    pub velocidade: u8,
}

fn soma(b: &[u8]) -> u8 {
    b.iter().fold(0, |s, x| s.wrapping_add(*x))
}

/// Quatro bits de dado embaixo e os mesmos bits invertidos em cima.
fn com_espelho(n: u8) -> u8 {
    (!n & 0xF) << 4 | (n & 0xF)
}

fn espelho_ok(b: u8) -> bool {
    b & 0xF == !b >> 4
}

/// Decifra uma mensagem do receptor. Devolve None se ela não for válida.
pub fn ler_entrada(dados: &[u8]) -> Option<Entrada> {
    let fio: [u8; TAMANHO_ENTRADA] = dados.get(..TAMANHO_ENTRADA)?.try_into().ok()?;
    let chave = (!fio[3]).rotate_left(4);
    let mut d = fio.map(|b| b ^ chave);
    d[3] = chave;
    if soma(&d[..8]) != d[8] {
        return None;
    }
    let valor = d[4];
    match d[0] {
        CHAMADA => Some(Entrada { tipo: CHAMADA, botoes: 0, valor }),
        TELA_PRETA => (d[5] & 1 == 1).then_some(Entrada { tipo: TELA_PRETA, botoes: 0, valor }),
        tipo => (espelho_ok(d[1]) && espelho_ok(d[2]))
            .then_some(Entrada { tipo, botoes: (d[2] & 0xF) << 4 | (d[1] & 0xF), valor }),
    }
}

/// Faz o papel do receptor. Usado pelo simulador e pelos testes.
pub fn montar_entrada(e: Entrada, chave: u8) -> [u8; TAMANHO_ENTRADA] {
    let preta = (e.tipo == TELA_PRETA) as u8;
    let mut d = [
        e.tipo, com_espelho(e.botoes), com_espelho(e.botoes >> 4), chave, e.valor, preta, 0, 0, 0,
    ];
    d[8] = soma(&d[..8]);
    let mut fio = d.map(|b| b ^ chave);
    fio[3] = !chave.rotate_left(4);
    fio
}

/// Resposta do computador, no formato do programa para Windows.
pub fn montar_saida(s: Saida, mascara: u8) -> [u8; TAMANHO_SAIDA] {
    let b = [
        0x5A,
        (s.vibrar as u8) << 1 | s.alarme as u8,
        s.efeito & 0xF | (s.fixo as u8) << 4,
        s.minutos,
        s.velocidade,
        0,
    ];
    let mut fio = [0; TAMANHO_SAIDA];
    for (f, x) in fio.iter_mut().zip(b) {
        *f = x ^ mascara;
    }
    fio[6] = !mascara;
    fio[7] = soma(&b) ^ mascara;
    fio
}

/// Faz o papel do receptor lendo a resposta. None se não for válida.
pub fn ler_saida(dados: &[u8]) -> Option<Saida> {
    let fio: [u8; TAMANHO_SAIDA] = dados.get(..TAMANHO_SAIDA)?.try_into().ok()?;
    let m = !fio[6];
    let b = fio.map(|x| x ^ m);
    if b[0] != 0x5A || soma(&b[..6]) != b[7] {
        return None;
    }
    Some(Saida {
        vibrar: b[1] & 2 != 0,
        alarme: b[1] & 1 != 0,
        efeito: b[2] & 0xF,
        fixo: b[2] & 0x10 != 0,
        minutos: b[3],
        velocidade: b[4],
    })
}
