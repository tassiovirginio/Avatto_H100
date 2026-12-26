//! Tudo o que dá para conferir sem uma tela: mensagens, botões, USB, preferências e desenho.

use h100_apresentador::app::Pedido;
use h100_apresentador::config::Config;
use h100_apresentador::controle::{Controle, Evento, Resposta, HOLOFOTE, LASER, LUPA};
use h100_apresentador::desenho::{alcance, efeito, opaca, ret, Fontes, Imagem, Lado, Tela};
use h100_apresentador::janela::{Acao, Janela, Medida, Tecla, Visao};
use h100_apresentador::protocolo as p;
use h100_apresentador::simulador::{Botao, Simulador, DADOS};
use h100_apresentador::usb::{self, Formato, Porta};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::{env, fs, process};

/// Números sem ordem aparente, iguais em toda execução.
struct Sorte(u64);

impl Sorte {
    fn novo(&mut self) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize
    }
}

fn entrada(tipo: u8, botoes: u8, valor: u8) -> p::Entrada {
    p::Entrada { tipo, botoes, valor }
}

// Mensagens

#[test]
fn vetor_calculado_a_mao() {
    // chave 0x3C -> no fio ~rol4(0x3C) = 0x3C. Claro: 01 E1 F0 3C 00 00 00 00, soma 0x0E.
    let fio = [0x01 ^ 0x3C, 0xE1 ^ 0x3C, 0xF0 ^ 0x3C, 0x3C, 0x3C, 0x3C, 0x3C, 0x3C, 0x0E ^ 0x3C];
    assert_eq!(p::ler_entrada(&fio), Some(entrada(1, p::SEGURANDO, 0)));
    // 5A 03 11 19 32 00, soma 0xB9, máscara 0x0F
    let s = p::Saida { vibrar: true, alarme: true, efeito: 1, fixo: true, minutos: 25, velocidade: 50 };
    assert_eq!(p::montar_saida(s, 0x0F), [0x55, 0x0C, 0x1E, 0x16, 0x3D, 0x0F, 0xF0, 0xB6]);
}

#[test]
fn ida_e_volta_com_todas_as_chaves() {
    for chave in 0..=255 {
        for tipo in [p::CHAMADA, p::TELA_PRETA, DADOS] {
            let e = entrada(tipo, if tipo == DADOS { chave } else { 0 }, 7);
            assert_eq!(p::ler_entrada(&p::montar_entrada(e, chave)), Some(e));
        }
        let s = p::Saida { vibrar: true, alarme: false, efeito: 2, fixo: true, minutos: chave, velocidade: 100 };
        assert_eq!(p::ler_saida(&p::montar_saida(s, chave)), Some(s));
    }
}

#[test]
fn recusa_mensagem_estragada_ou_curta() {
    let bom = p::montar_entrada(entrada(DADOS, p::SEGURANDO, 0), 0x3C);
    for i in [0, 1, 2, 4, 5, 8] {
        let mut ruim = bom;
        ruim[i] ^= 0x04;
        assert_eq!(p::ler_entrada(&ruim), None, "byte {i}");
    }
    assert_eq!(p::ler_entrada(&bom[..8]), None);
    assert_eq!(p::ler_entrada(&[]), None);
}

#[test]
fn lixo_nunca_quebra() {
    let (mut s, mut c) = (Sorte(1), Controle::default());
    for _ in 0..200_000 {
        let n = s.novo() % 12;
        let b: Vec<u8> = (0..n).map(|_| s.novo() as u8).collect();
        c.receber(&b, Instant::now());
        p::ler_saida(&b);
        usb::ler_descritor(&b);
    }
}

// Botões

struct Teste {
    c: Controle,
    agora: Instant,
}

impl Teste {
    fn novo() -> Self {
        let mut c = Controle::default();
        c.receptor_presente(true);
        Teste { c, agora: Instant::now() }
    }

    fn botao(&mut self, botoes: u8) -> Option<Resposta> {
        self.c.receber(&p::montar_entrada(entrada(DADOS, botoes, 0), 0x5B), self.agora)
    }

    fn tipo(&mut self, tipo: u8) -> Option<Resposta> {
        self.c.receber(&p::montar_entrada(entrada(tipo, 0, 0), 0x5B), self.agora)
    }

    fn passa(&mut self, segundos: f32) {
        self.agora += Duration::from_secs_f32(segundos);
    }

    fn quantos(&self, e: Evento) -> usize {
        self.c.eventos.iter().filter(|x| **x == e).count()
    }
}

fn lida(r: Option<Resposta>) -> p::Saida {
    p::ler_saida(&r.expect("faltou a resposta")).expect("resposta inválida")
}

#[test]
fn chamada_e_respondida() {
    let mut t = Teste::novo();
    let s = lida(t.tipo(p::CHAMADA));
    let igual = p::Saida { vibrar: false, alarme: false, efeito: 0, fixo: false, minutos: 0, velocidade: 50 };
    assert_eq!(s, igual);
    assert!(t.c.online);
}

#[test]
fn segurar_abre_e_soltar_fecha() {
    let mut t = Teste::novo();
    t.botao(p::SEGURANDO);
    assert!(t.c.aberto);
    t.botao(0);
    assert!(!t.c.aberto);
}

#[test]
fn mensagem_repetida_nao_repete_acao() {
    let mut t = Teste::novo();
    t.botao(p::AUMENTAR);
    t.botao(p::AUMENTAR);
    assert_eq!(t.c.tamanho, 42);
    t.botao(0);
    t.botao(p::DIMINUIR);
    assert_eq!(t.c.tamanho, 40);
}

#[test]
fn tamanho_tem_limites() {
    let mut t = Teste::novo();
    for (botao, fim) in [(p::AUMENTAR, 100), (p::DIMINUIR, 0)] {
        for _ in 0..120 {
            t.botao(botao);
            t.botao(0);
        }
        assert_eq!(t.c.tamanho, fim);
    }
}

#[test]
fn clique_duplo_roda_os_efeitos() {
    let mut t = Teste::novo();
    for certo in [LUPA, LASER, HOLOFOTE] {
        t.botao(p::PROXIMO_EFEITO);
        t.botao(0);
        assert_eq!(t.c.efeito, certo);
    }
}

#[test]
fn tela_preta_liga_desliga_e_fecha_efeito() {
    let mut t = Teste::novo();
    t.botao(p::SEGURANDO);
    t.tipo(p::TELA_PRETA);
    assert!(t.c.preta && !t.c.aberto);
    t.tipo(p::TELA_PRETA);
    assert!(!t.c.preta);
}

#[test]
fn abrir_efeito_sai_da_tela_preta() {
    let mut t = Teste::novo();
    t.tipo(p::TELA_PRETA);
    t.botao(p::SEGURANDO);
    assert!(!t.c.preta && t.c.aberto);
}

#[test]
fn fixar_avisa_o_aparelho_e_solta_ao_mover() {
    let mut t = Teste::novo();
    t.botao(p::SEGURANDO);
    assert!(lida(t.botao(p::FIXAR)).fixo);
    assert!(t.c.aberto);
    assert!(!lida(t.c.soltar_fixo(t.agora)).fixo);
    assert!(!t.c.aberto);
}

#[test]
fn laser_nao_fixa() {
    let mut t = Teste::novo();
    t.c.efeito = LASER;
    t.botao(p::SEGURANDO);
    t.botao(p::FIXAR);
    assert!(!t.c.aberto && !t.c.fixo);
}

#[test]
fn bateria() {
    let mut t = Teste::novo();
    t.botao(p::BATERIA_FRACA);
    assert!(t.c.bateria_fraca);
    t.botao(0);
    assert!(!t.c.bateria_fraca);
    assert_eq!(t.quantos(Evento::Bateria), 2);
}

#[test]
fn tres_segundos_sem_sinal_desliga_e_fecha_efeito() {
    let mut t = Teste::novo();
    t.botao(p::SEGURANDO);
    t.passa(2.9);
    t.c.passo(t.agora);
    assert!(t.c.online);
    t.passa(0.2);
    t.c.passo(t.agora);
    assert!(!t.c.online && !t.c.aberto);
    t.botao(p::SEGURANDO);
    assert!(t.c.aberto, "volta a funcionar com o mesmo botão apertado");
}

#[test]
fn antiperda_so_apos_20s_e_so_se_ligado() {
    fn espera(t: &mut Teste, s: f32) {
        for _ in 0..(s * 4.0) as u32 {
            t.passa(0.25);
            t.c.passo(t.agora);
        }
    }
    let mut t = Teste::novo();
    t.tipo(p::CHAMADA);
    espera(&mut t, 30.0);
    assert_eq!(t.quantos(Evento::Perda), 0);
    t.c.antiperda = true;
    t.tipo(p::CHAMADA);
    espera(&mut t, 19.5);
    assert_eq!(t.quantos(Evento::Perda), 0);
    espera(&mut t, 4.0);
    assert_eq!(t.quantos(Evento::Perda), 2);
    t.c.receptor_presente(false);
    espera(&mut t, 10.0);
    assert_eq!(t.quantos(Evento::Perda), 2);
}

#[test]
fn alarme_conta_vibra_e_para_de_vibrar() {
    let mut t = Teste::novo();
    t.c.iniciar_alarme(2, t.agora);
    assert_eq!(lida(Some(t.c.resposta(t.agora))).minutos, 2);
    t.passa(61.0);
    let s = lida(t.tipo(p::CHAMADA));
    assert_eq!((s.minutos, s.alarme), (1, true));
    t.passa(60.0);
    let s = lida(t.c.passo(t.agora));
    assert_eq!((s.vibrar, s.alarme, s.minutos), (true, false, 0));
    assert_eq!(t.quantos(Evento::Fim), 1);
    t.botao(p::VIBROU);
    assert!(!lida(Some(t.c.resposta(t.agora))).vibrar);
}

#[test]
fn alarme_respeita_limites() {
    let mut t = Teste::novo();
    t.c.iniciar_alarme(255, t.agora);
    assert_eq!(t.c.minutos_restantes(t.agora), 199);
    t.c.iniciar_alarme(0, t.agora);
    assert_eq!(t.c.minutos_restantes(t.agora), 1);
}

// USB

fn bytes(hexa: &str) -> Vec<u8> {
    (0..hexa.len()).step_by(2).map(|i| u8::from_str_radix(&hexa[i..i + 2], 16).unwrap()).collect()
}

const DO_FABRICANTE: &str = "0600ff0901a1010902150026ff00750895098102090395089102c0";
const DE_TECLADO: &str = "05010906a101050719e029e715002501750195088102950575010508190129059102950175039101c0";

/// Uma pasta só deste teste, apagada no fim.
struct Pasta(PathBuf);

impl Pasta {
    fn nova(nome: &str) -> Self {
        let p = env::temp_dir().join(format!("h100 {nome} {}", process::id())); // com espaço no nome
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        Pasta(p)
    }
}

impl Drop for Pasta {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn aparelho(base: &Path, nome: &str, hid: &str, descritor: &str) {
    let d = base.join(nome).join("device");
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join("uevent"), format!("DRIVER=hid-generic\nHID_ID={hid}\n")).unwrap();
    fs::write(d.join("report_descriptor"), bytes(descritor)).unwrap();
}

#[test]
fn escolhe_a_interface_do_fabricante() {
    let base = Pasta::nova("usb");
    let h100 = "0003:00000C45:00008101";
    aparelho(&base.0, "hidraw0", "0003:0000046D:0000C52B", DO_FABRICANTE);
    aparelho(&base.0, "hidraw1", h100, DE_TECLADO);
    assert_eq!(usb::procurar(&base.0), None);
    aparelho(&base.0, "hidraw2", h100, DO_FABRICANTE);
    let formato = Formato { entrada_numerada: false, id_saida: 0, bytes_saida: 8 };
    assert_eq!(usb::procurar(&base.0), Some(("/dev/hidraw2".into(), formato)));
    assert_eq!(usb::procurar(Path::new("/nao/existe")), None);
}

#[test]
fn relatorio_numerado() {
    let d = bytes("0600ff0901a101850209027508950981028503090395209102c0");
    let certo = Formato { entrada_numerada: true, id_saida: 3, bytes_saida: 32 };
    assert_eq!(usb::ler_descritor(&d), Some(certo));
}

#[test]
fn descritor_cortado_nao_quebra() {
    let d = bytes(DO_FABRICANTE);
    for n in 0..d.len() {
        usb::ler_descritor(&d[..n]);
    }
}

// Simulador -> soquete -> Porta -> Controle -> soquete -> visor do simulador

fn roda(s: &mut Simulador, porta: &mut Porta, c: &mut Controle, agora: Instant) {
    while let Some(dados) = porta.ler().unwrap() {
        if let Some(r) = c.receber(&dados, agora) {
            porta.escrever(&r).unwrap();
        }
    }
    s.ler_respostas();
}

#[test]
fn apresentacao_completa() {
    let (mut s, mut porta) = Simulador::novo().unwrap();
    let (mut c, agora) = (Controle::default(), Instant::now());
    c.iniciar_alarme(10, agora);
    s.pulso();
    roda(&mut s, &mut porta, &mut c, agora);
    assert_eq!(s.visor.unwrap().minutos, 10);
    for b in [Botao::CliqueDuplo, Botao::Segurar, Botao::Aumentar] {
        s.apertar(b);
    }
    roda(&mut s, &mut porta, &mut c, agora);
    assert_eq!((c.efeito, c.aberto, c.tamanho), (LUPA, true, 42));
    s.apertar(Botao::Fixar);
    roda(&mut s, &mut porta, &mut c, agora);
    assert!(s.visor.unwrap().fixo);
    s.apertar(Botao::Soltar);
    s.apertar(Botao::TelaPreta);
    roda(&mut s, &mut porta, &mut c, agora);
    assert!(c.preta);
    let depois = agora + Duration::from_secs(601);
    porta.escrever(&c.passo(depois).unwrap()).unwrap();
    s.ler_respostas();
    roda(&mut s, &mut porta, &mut c, depois);
    assert_eq!(s.vibracoes, 1);
    assert!(!c.vibrar);
}

#[test]
fn receptor_retirado() {
    let (s, mut porta) = Simulador::novo().unwrap();
    assert!(porta.ler().unwrap().is_none());
    drop(s);
    assert!(porta.ler().is_err() || porta.escrever(&[0; 8]).is_err());
}

// Preferências e opções

#[test]
fn preferencias_vao_e_voltam() {
    let c = Config {
        efeito: 2, tamanho: 66, escuridao: 85, zoom: 2.75, cor: 0x00D020, cursor: true,
        velocidade: 5, antiperda: true, minutos: 199,
    };
    assert_eq!(Config::ler(&c.escrever()), c);
}

#[test]
fn preferencias_estragadas_viram_o_padrao() {
    for t in ["", "{", "[]", "{\"efeito\":", "{\"cor\": \"#zz\", \"zoom\": null, \"minutos\": \"\"}"] {
        assert_eq!(Config::ler(t), Config::default(), "{t}");
    }
    let c = Config::ler(r##"{"efeito": 9, "zoom": 3, "cor": "#é12", "tamanho": -4, "mostrar_seta": true}"##);
    let certo = Config { efeito: 2, zoom: 3.0, tamanho: 0, cursor: true, ..Config::default() };
    assert_eq!(c, certo);
}

#[test]
fn seta_escondida_mesmo_vindo_da_versao_antiga() {
    assert!(!Config::default().cursor);
    // A 0.2 guardava "cursor": true sem a pessoa ter escolhido.
    assert!(!Config::ler(r#"{"cursor": true}"#).cursor);
}

#[test]
fn opcoes_do_programa() {
    let p = Pedido::ler(&["--simular", "--fazer", "preta"]).unwrap();
    assert_eq!(p, Pedido { fundo: false, simular: true, fazer: Some("preta".into()) });
    assert_eq!(Pedido::ler::<&str>(&[]), Some(Pedido::default()));
    for ruim in [&["--fazer"][..], &["--fazer", "voar"], &["preta"]] {
        assert_eq!(Pedido::ler(ruim), None);
    }
}

// Letras e desenho

const TEXTOS: &str = "ABCXYZ abcxyz 0123456789 áàâãçéêíóôõúüÁÃÇÉÕ .,:;!?()/%+–-“”•…";

#[test]
fn fontes_tem_o_portugues() {
    let mut f = Fontes::novas();
    for fonte in [&mut f.normal, &mut f.forte] {
        for c in TEXTOS.chars() {
            assert!(fonte.tem(c), "falta {c:?}");
            assert!(fonte.avanco(c, 16.0) > 1.0, "{c:?}");
            let l = fonte.letra(c, 32.0);
            let maior = l.pontos.iter().max().copied().unwrap_or(0);
            assert_eq!(maior > 200, c != ' ', "{c:?}");
            // A borda direita e a de baixo ficam limpas: nada escorreu.
            assert!((0..l.h).all(|y| l.pontos[y * l.w + l.w - 1] < 255), "{c:?}");
        }
    }
}

#[test]
fn tamanho_e_furo_das_letras() {
    let mut f = Fontes::novas();
    // O "o" tem miolo vazio; o hífen é uma barra cheia; o "ã" é mais alto que o "a".
    let o = f.normal.letra('o', 60.0);
    assert_eq!(o.pontos[o.h / 2 * o.w + o.w / 2], 0);
    let h = f.normal.letra('-', 60.0);
    assert_eq!(h.pontos[h.h / 2 * h.w + h.w / 2], 255);
    let a = f.normal.letra('a', 60.0).h;
    assert!(f.normal.letra('ã', 60.0).h > a + 8);
    // A área pintada cresce com o quadrado do tamanho.
    let area = |l: &h100_apresentador::fonte::Letra| l.pontos.iter().map(|p| *p as f32).sum::<f32>();
    let (p, g) = (area(f.normal.letra('S', 20.0)), area(f.normal.letra('S', 80.0)));
    assert!((g / p / 16.0 - 1.0).abs() < 0.03, "{}", g / p);
}

fn tela(w: usize, h: usize, escala: f32, f: impl FnOnce(&mut Tela)) -> Vec<u32> {
    let mut pontos = vec![0; w * h];
    f(&mut Tela::nova(&mut pontos, w, h, escala));
    pontos
}

#[test]
fn holofote_escurece_so_em_volta() {
    let c = Config { escuridao: 70, ..Config::default() };
    let t = tela(200, 100, 2.0, |t| efeito(t, &c, HOLOFOTE, Some((50.0, 25.0)), 20.0, None, 1.0));
    assert_eq!(t[50 * 200 + 100], 0);
    assert_eq!(t[50 * 200 + 135], 0);
    assert_eq!(t[50 * 200 + 145], 179 << 24);
    let sem_mouse = tela(200, 100, 2.0, |t| efeito(t, &c, HOLOFOTE, None, 20.0, None, 1.0));
    assert!(sem_mouse.iter().all(|p| *p == 179 << 24));
}

#[test]
fn lupa_aumenta_a_foto() {
    let c = Config { zoom: 2.0, ..Config::default() };
    // Metade esquerda vermelha, metade direita azul, com a divisa em x = 100.
    let pontos = (0..200 * 200).map(|i| opaca(if i % 200 < 100 { 0xFF0000 } else { 0x0000FF })).collect();
    let foto = Imagem { w: 200, h: 200, pontos };
    let t = tela(200, 200, 1.0, |t| efeito(t, &c, LUPA, Some((90.0, 100.0)), 50.0, Some(&foto), 1.0));
    // A divisa estava a 10 pontos do centro; com 2x fica a 20.
    assert_eq!(t[100 * 200 + 107], opaca(0xFF0000));
    assert_eq!(t[100 * 200 + 113], opaca(0x0000FF));
    assert_eq!(t[100 * 200 + 160], 0);
}

#[test]
fn foto_de_tela_girada_fica_em_pe() {
    // Em pé:  1 2 3
    //         4 5 6
    let certa = (3, 2, vec![1, 2, 3, 4, 5, 6]);
    for (giro, w, h, foto) in [
        (0, 3, 2, [1, 2, 3, 4, 5, 6]),
        (1, 2, 3, [3, 6, 2, 5, 1, 4]), // girada para a esquerda
        (2, 3, 2, [6, 5, 4, 3, 2, 1]),
        (3, 2, 3, [4, 1, 5, 2, 6, 3]), // girada para a direita
        (4, 3, 2, [3, 2, 1, 6, 5, 4]), // espelho
        (5, 2, 3, [1, 4, 2, 5, 3, 6]),
        (6, 3, 2, [4, 5, 6, 1, 2, 3]), // de cabeça para baixo no espelho
        (7, 2, 3, [6, 3, 5, 2, 4, 1]),
    ] {
        let i = Imagem { w, h, pontos: foto.to_vec() }.em_pe(giro);
        assert_eq!((i.w, i.h, i.pontos), certa, "giro {giro}");
    }
}

#[test]
fn redesenhar_so_um_pedaco_da_no_mesmo() {
    // É o que mantém o efeito leve: o ponteiro anda e só a área antiga e a nova mudam.
    let foto = Imagem { w: 400, h: 300, pontos: (0..400 * 300u32).map(|i| opaca(i * 37)).collect() };
    for qual in [HOLOFOTE, LUPA, LASER] {
        for escala in [1.0, 1.5] {
            let (w, h) = ((400.0 * escala) as usize, (300.0 * escala) as usize);
            let c = Config::default();
            let (a, b, r) = ((120.3, 90.7), (180.0, 140.4), 60.0);
            let inteira = tela(w, h, escala, |t| efeito(t, &c, qual, Some(b), r, Some(&foto), 1.0));
            let aos_poucos = tela(w, h, escala, |t| {
                efeito(t, &c, qual, Some(a), r, Some(&foto), 1.0);
                t.cortar(alcance(qual, a.0, a.1, r).uniao(&alcance(qual, b.0, b.1, r)));
                t.limpar(0);
                efeito(t, &c, qual, Some(b), r, Some(&foto), 1.0);
            });
            assert!(inteira == aos_poucos, "efeito {qual}, escala {escala}");
        }
    }
}

#[test]
fn desenhar_fora_da_tela_nao_quebra() {
    let mut f = Fontes::novas();
    for (x, y) in [(-500.0, -500.0), (-10.0, 5.0), (49.0, 49.0), (900.0, 20.0)] {
        tela(50, 50, 1.25, |t| {
            t.caixa(ret(x, y, 30.0, 30.0), 8.0, opaca(1));
            t.borda(ret(x, y, 30.0, 30.0), 8.0, 2.0, opaca(1));
            t.texto(&mut f.normal, "Ação", x, y, 14.0, opaca(0), Lado::Meio);
            for qual in 0..3 {
                efeito(t, &Config::default(), qual, Some((x, y)), 60.0, None, 1.0);
            }
        });
    }
}

// Janela

struct Aberta {
    j: Janela,
    v: Visao,
    f: Fontes,
    w: usize,
    h: usize,
}

impl Aberta {
    fn nova(w: usize, h: usize) -> Self {
        let v = Visao { situacao: "Simulando".into(), pode_simular: true, simulando: true, ..Visao::default() };
        let mut a = Aberta { j: Janela::default(), v, f: Fontes::novas(), w, h };
        a.desenhar();
        a
    }

    fn desenhar(&mut self) -> Vec<u32> {
        tela(self.w, self.h, 1.0, |t| self.j.desenhar(t, &mut self.f, &self.v))
    }

    fn clicar(&mut self, x: f32, y: f32) -> Option<Acao> {
        self.j.mover(Some((x, y)));
        self.j.apertar(&self.v);
        self.j.soltar(&self.v)
    }

    /// Tudo o que responde a clique no que está à vista.
    fn acoes(&mut self) -> Vec<Acao> {
        let mut achadas = vec![];
        for y in (0..self.h).step_by(6) {
            for x in (0..self.w).step_by(6) {
                match self.clicar(x as f32, y as f32) {
                    Some(a) if !achadas.contains(&a) => achadas.push(a),
                    _ => {}
                }
            }
        }
        achadas
    }
}

#[test]
fn todos_os_botoes_respondem_ao_clique() {
    let mut a = Aberta::nova(560, 1200);
    let vistas = a.acoes();
    for certa in [
        Acao::Aba(1), Acao::Aba(2), Acao::Fechar, Acao::Tecla(Tecla::Proximo), Acao::Tecla(Tecla::Sair),
        Acao::Preta, Acao::Testar, Acao::Tempo, Acao::Somar(Medida::Minutos, -5.0), Acao::Simular,
        Acao::Aparelho(Botao::Segurar), Acao::Aparelho(Botao::TelaPreta),
    ] {
        assert!(vistas.contains(&certa), "{certa:?}");
    }
    a.v.config.efeito = LASER;
    a.j.trocar_aba(1);
    a.desenhar();
    let vistas = a.acoes();
    assert!(vistas.contains(&Acao::Cor(0x00D020)) && vistas.contains(&Acao::Cursor));
    a.j.trocar_aba(2);
    a.desenhar();
    let vistas = a.acoes();
    assert!(vistas.contains(&Acao::Encerrar) && vistas.contains(&Acao::Autostart));
}

#[test]
fn arrastar_a_barra_muda_o_valor_e_soltar_fora_cancela_botao() {
    let mut a = Aberta::nova(560, 900);
    a.j.trocar_aba(1);
    a.desenhar();
    let mut c = Config::default();
    // Acha a barra de tamanho, aperta e arrasta para além da ponta.
    let y = (300..500).find(|y| {
        a.j.mover(Some((400.0, *y as f32)));
        let achou = matches!(a.j.apertar(&a.v).1, Some((Acao::Barra(Medida::Tamanho), _)));
        a.j.soltar(&a.v);
        achou
    });
    a.j.mover(Some((400.0, y.unwrap() as f32)));
    a.j.apertar(&a.v);
    let (_, v) = a.j.mover(Some((559.0, 10.0))).unwrap();
    Medida::Tamanho.mudar(&mut c, v);
    assert_eq!(c.tamanho, 100);
    let (_, v) = a.j.mover(Some((0.0, 10.0))).unwrap();
    Medida::Tamanho.mudar(&mut c, v);
    assert_eq!(c.tamanho, 0);
    assert_eq!(a.j.soltar(&a.v), None);
    // Apertar a aba e soltar longe não troca de aba.
    a.j.mover(Some((280.0, 25.0)));
    a.j.apertar(&a.v);
    a.j.mover(Some((280.0, 400.0)));
    assert_eq!(a.j.soltar(&a.v), None);
}

#[test]
fn teclado_passa_por_tudo_e_rola() {
    let mut a = Aberta::nova(420, 420);
    let (mut vistas, tab, enter) = (vec![], 15, 28);
    for _ in 0..40 {
        a.j.tecla(tab, false, &a.v);
        a.desenhar();
        if let Some(x) = a.j.tecla(enter, false, &a.v) {
            if !vistas.contains(&x) {
                vistas.push(x);
            }
        }
    }
    assert!(vistas.contains(&Acao::Aparelho(Botao::TelaPreta)) && vistas.contains(&Acao::Aba(1)));
    a.j.trocar_aba(1);
    a.desenhar();
    let direita = 106;
    let mudou = (0..12).any(|_| {
        a.j.tecla(tab, false, &a.v);
        a.j.tecla(direita, false, &a.v) == Some(Acao::Somar(Medida::Tamanho, 2.0))
    });
    assert!(mudou);
}

#[test]
fn janela_em_qualquer_tamanho_e_escala() {
    let mut f = Fontes::novas();
    for aba in 0..3 {
        for (w, h, e) in [(1, 1, 1.0), (200, 100, 1.0), (840, 840, 2.0), (2400, 1300, 1.25)] {
            let mut j = Janela::default();
            j.trocar_aba(aba);
            j.rolar(9999.0);
            let v = Visao { problema: "Falta algo".into(), recado: "Oi".into(), alarme: true, ..Visao::default() };
            tela(w, h, e, |t| j.desenhar(t, &mut f, &v));
        }
    }
}
