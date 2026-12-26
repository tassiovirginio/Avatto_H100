//! Tudo o que dá para conferir sem uma tela: mensagens, botões, USB, preferências e desenho.

use h100_apresentador::app::Pedido;
use h100_apresentador::config::Config;
use h100_apresentador::controle::{
    Apoio, Controle, Evento, Resposta, ANEL, APOIOS, CAIXA, CORTINA, DESFOQUE, EFEITOS, FAIXA, HOLOFOTE, LASER, LUPA,
    RASTRO, TINTA, TODOS, TODOS_OS_APOIOS,
};
use h100_apresentador::desenho::{alcance, efeito, opaca, ret, Fontes, Imagem, Lado, Ret, Tela};
use h100_apresentador::janela::{Acao, Janela, Medida, Tecla, Visao};
use h100_apresentador::palco::{self, Cena, Desenhado, Foto};
use h100_apresentador::protocolo as p;
use h100_apresentador::simulador::{Botao, Simulador, DADOS};
use h100_apresentador::tinta::{ponta, viva, vida, Folha, Pedaco, Riscos, Viva};
use h100_apresentador::usb::{self, Formato, Porta};
use std::time::{Duration, Instant};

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
    let roda = |t: &mut Teste, certos: &[u8]| {
        for certo in certos {
            t.botao(p::PROXIMO_EFEITO);
            t.botao(0);
            assert_eq!(t.c.efeito, *certo);
        }
    };
    roda(&mut t, &[1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1]);
    // Só os marcados entram.
    t.c.marcados = 1 << HOLOFOTE | 1 << LASER | 1 << CORTINA;
    roda(&mut t, &[LASER, CORTINA, HOLOFOTE, LASER]);
    t.c.marcados = 1 << LASER;
    roda(&mut t, &[LASER]);
    // Sem nenhum marcado nada quebra, e nada aparece.
    t.c.marcados = 0;
    roda(&mut t, &[LASER, LASER]);
    assert_eq!(t.c.escolhido(), None);
}

#[test]
fn aparelho_recebe_um_efeito_que_conhece() {
    let mut t = Teste::novo();
    for (e, certo) in [0, 1, 2, 0, 2, 2, 0, 0, 0, 0].into_iter().enumerate() {
        t.c.efeito = e as u8;
        assert_eq!(lida(t.tipo(p::CHAMADA)).efeito, certo, "{}", EFEITOS[e]);
    }
}

#[test]
fn efeitos_de_tela_ligam_trocam_e_desligam() {
    let mut t = Teste::novo();
    for a in APOIOS {
        t.c.alternar_apoio(a);
        assert_eq!(t.c.apoio, Some(a));
    }
    t.c.alternar_apoio(Apoio::Borrao);
    assert_eq!(t.c.apoio, None);
    // O botão da tela preta sai do efeito de tela, sem escurecer; de novo, escurece.
    t.c.alternar_apoio(Apoio::Quadro);
    t.tipo(p::TELA_PRETA);
    assert!(t.c.apoio.is_none() && !t.c.preta);
    t.tipo(p::TELA_PRETA);
    assert!(t.c.preta);
    t.c.alternar_apoio(Apoio::Marcar);
    assert!(!t.c.preta);
    // Segurar o círculo risca, sem fixar nem sair.
    t.botao(p::SEGURANDO);
    assert!(t.c.aberto && t.c.apoio == Some(Apoio::Marcar));
    t.botao(p::FIXAR);
    assert!(!t.c.fixo && t.c.apoio == Some(Apoio::Marcar));
    // Na tela branca não há o que riscar: volta para o efeito do ponteiro.
    t.c.alternar_apoio(Apoio::Branca);
    t.botao(p::SEGURANDO);
    assert!(t.c.aberto && t.c.apoio.is_none());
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
fn laser_e_tinta_nao_fixam() {
    for e in 0..EFEITOS.len() as u8 {
        let mut t = Teste::novo();
        t.c.efeito = e;
        t.botao(p::SEGURANDO);
        t.botao(p::FIXAR);
        let fixa = ![LASER, RASTRO, TINTA].contains(&e);
        assert_eq!((t.c.aberto, t.c.fixo), (fixa, fixa), "{}", EFEITOS[e as usize]);
    }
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

/// No Linux, as interfaces são pastas do sistema.
#[cfg(unix)]
mod pastas {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::{env, fs, process};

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
        velocidade: 5, antiperda: true, minutos: 199, pausa: 12, contorno: false,
        efeitos: TODOS & !(1 << LUPA | 1 << CORTINA), apoios: Apoio::Quadro.bit(),
    };
    assert_eq!(Config::ler(&c.escrever()), c);
    let nenhum = Config { efeitos: 0, apoios: 0, ..Config::default() };
    assert_eq!(Config::ler(&nenhum.escrever()), nenhum);
}

#[test]
fn preferencias_da_0_3_continuam_valendo() {
    let velho = r##"{
  "efeito": 2,
  "tamanho": 66,
  "escuridao": 85,
  "zoom": 2.75,
  "cor": "#00d020",
  "mostrar_seta": true,
  "velocidade": 5,
  "antiperda": true,
  "minutos": 30
}"##;
    let certo = Config {
        efeito: LASER, tamanho: 66, escuridao: 85, zoom: 2.75, cor: 0x00D020, cursor: true,
        velocidade: 5, antiperda: true, minutos: 30, ..Config::default()
    };
    assert_eq!(Config::ler(velho), certo);
    assert_eq!((certo.efeitos, certo.apoios), (TODOS, TODOS_OS_APOIOS));
}

#[test]
fn desmarcar_o_efeito_atual_passa_para_o_proximo() {
    let mut c = Config { efeito: LUPA, ..Config::default() };
    c.marcar(HOLOFOTE);
    assert_eq!(c.efeito, LUPA, "desmarcar outro não troca");
    c.marcar(LUPA);
    assert_eq!(c.escolhido(), Some(LASER));
    c.marcar(CORTINA);
    c.escolher(ANEL);
    c.marcar(ANEL);
    assert_eq!(c.escolhido(), Some(LASER), "dá a volta");
    for e in 0..EFEITOS.len() as u8 {
        if c.efeitos >> e & 1 == 1 {
            c.marcar(e);
        }
    }
    assert_eq!((c.efeitos, c.escolhido()), (0, None));
    // Marcar um com todos desmarcados já o escolhe.
    c.marcar(FAIXA);
    assert_eq!(c.escolhido(), Some(FAIXA));
    // Um arquivo com o efeito atual desmarcado também se acerta.
    let c = Config::ler(r#"{"efeito": 0, "desativados": "holofote lupa nada quadro"}"#);
    assert_eq!((c.escolhido(), c.apoios), (Some(LASER), TODOS_OS_APOIOS & !Apoio::Quadro.bit()));
}

#[test]
fn preferencias_estragadas_viram_o_padrao() {
    for t in ["", "{", "[]", "{\"efeito\":", "{\"cor\": \"#zz\", \"zoom\": null, \"minutos\": \"\"}"] {
        assert_eq!(Config::ler(t), Config::default(), "{t}");
    }
    let c = Config::ler(r##"{"efeito": 99, "zoom": 3, "cor": "#é12", "tamanho": -4, "mostrar_seta": true}"##);
    let certo = Config { efeito: CORTINA, zoom: 3.0, tamanho: 0, cursor: true, ..Config::default() };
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
    for a in APOIOS {
        assert!(Pedido::ler(&["--fazer", a.funcao()]).is_some());
    }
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
    for qual in 0..EFEITOS.len() as u8 {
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
            for qual in 0..EFEITOS.len() as u8 {
                efeito(t, &Config::default(), qual, Some((x, y)), 60.0, None, 1.0);
            }
            t.risco(&Pedaco { a: (x, y), b: (y, x), grossura: 9.0, cor: opaca(1) });
            t.mosaico(ret(x, y, 30.0, 30.0), None);
        });
    }
}

#[test]
fn cada_efeito_mostra_e_esconde_o_que_deve() {
    let c = Config { escuridao: 70, cor: 0x00D020, contorno: false, ..Config::default() };
    let escuro = 179 << 24;
    let ver = |qual, centro: Option<(f32, f32)>, x: usize, y: usize| {
        tela(400, 200, 1.0, |t| efeito(t, &c, qual, centro, 40.0, None, 1.0))[y * 400 + x]
    };
    let meio = Some((200.0, 100.0));
    // Faixa: acesa de um lado ao outro, 24 para cima e para baixo.
    for x in [0, 399] {
        assert_eq!((ver(FAIXA, meio, x, 100), ver(FAIXA, meio, x, 78)), (0, 0));
        assert_eq!((ver(FAIXA, meio, x, 70), ver(FAIXA, meio, x, 130)), (escuro, escuro));
    }
    // Caixa: mais larga que alta.
    assert_eq!((ver(CAIXA, meio, 255, 100), ver(CAIXA, meio, 200, 130)), (0, 0));
    assert_eq!((ver(CAIXA, meio, 270, 100), ver(CAIXA, meio, 200, 140)), (escuro, escuro));
    // Anel: a cor na borda, nada dentro nem fora.
    assert_eq!(ver(ANEL, meio, 217, 100), opaca(0x00D020));
    assert_eq!((ver(ANEL, meio, 200, 100), ver(ANEL, meio, 260, 100), ver(ANEL, None, 200, 100)), (0, 0, 0));
    // Cortina: nada acima; abaixo, nem um ponto transparente.
    assert_eq!(ver(CORTINA, meio, 10, 98), 0);
    for y in 101..200 {
        assert_eq!(ver(CORTINA, meio, 10, y) >> 24, 255, "{y}");
    }
    assert_eq!(ver(CORTINA, None, 10, 150), 0, "em outro monitor não há cortina");
    // Sem a foto, o desfoque vira um holofote.
    assert_eq!((ver(DESFOQUE, meio, 200, 100), ver(DESFOQUE, meio, 10, 10)), (0, escuro));
}

/// Listras pretas e brancas de `n` pontos.
fn listras(w: usize, h: usize, n: usize) -> Imagem {
    Imagem { w, h, pontos: (0..w * h).map(|i| opaca(if i % w / n % 2 == 0 { 0 } else { 0xFF_FFFF })).collect() }
}

/// A maior diferença de brilho entre a coluna mais clara e a mais escura do meio.
fn contraste(i: &Imagem) -> u32 {
    let linha = &i.pontos[i.h / 2 * i.w + 10..i.h / 2 * i.w + i.w - 10];
    let v = linha.iter().map(|p| p & 255);
    v.clone().max().unwrap() - v.min().unwrap()
}

#[test]
fn desfoque_e_mosaico_deixam_ilegivel() {
    // Traços de 6 pontos numa tela de 1080: letras de um texto comum.
    let foto = listras(1920, 1080, 6);
    assert_eq!(contraste(&foto), 255);
    assert!(contraste(&Foto::Desfoque.preparar(foto.clone())) < 40);
    let m = Foto::Mosaico.preparar(foto.clone());
    assert_eq!((m.w, m.h), (56, 32));
    assert!(contraste(&m) < 60);
    assert_eq!(Foto::Lupa.preparar(foto.clone()), foto);
    // Uma tela minúscula ou vazia não quebra.
    for (w, h) in [(0, 0), (1, 1), (3, 900)] {
        for tipo in [Foto::Desfoque, Foto::Mosaico] {
            tipo.preparar(Imagem { w, h, pontos: vec![7; w * h] });
        }
    }
}

#[test]
fn risco_transparente_nao_escurece_onde_se_cruza() {
    let (grossura, cor) = ponta(false, 40, 0xFFE000);
    let p = |a, b| Pedaco { a, b, grossura, cor };
    let mut f = Folha::default();
    f.riscar(p((20.0, 50.0), (60.0, 50.0)));
    let sozinho = f.imagem(200, 100, 1.0).pontos[50 * 200 + 40];
    assert!(sozinho >> 24 > 80 && sozinho >> 24 < 130, "dá para ler embaixo");
    f.riscar(p((60.0, 50.0), (20.0, 50.0)));
    f.riscar(p((40.0, 20.0), (40.0, 80.0)));
    assert_eq!(f.imagem(200, 100, 1.0).pontos[50 * 200 + 40], sozinho);
    // Desenhar aos poucos dá o mesmo que de uma vez, também depois de mudar a escala.
    let mut g = Folha::default();
    for (a, b) in [((20.0, 50.0), (60.0, 50.0)), ((60.0, 50.0), (20.0, 50.0)), ((40.0, 20.0), (40.0, 80.0))] {
        g.riscar(p(a, b));
    }
    assert!(g.imagem(200, 100, 1.0) == f.imagem(200, 100, 1.0));
    assert!(g.imagem(400, 200, 2.0) == f.imagem(400, 200, 2.0));
    assert_eq!(f.desde(3), None);
    assert!(f.desde(2).unwrap().contem(40.0, 80.0) && !f.desde(2).unwrap().contem(100.0, 50.0));
    let antes = f.versao;
    f.limpar();
    assert!(f.vazia() && f.versao != antes && f.imagem(200, 100, 1.0).pontos.iter().all(|p| *p == 0));
}

#[test]
fn riscos_vivos_somem_na_hora_certa() {
    let agora = Instant::now();
    for (e, s) in [(RASTRO, 0.7), (TINTA, 4.0)] {
        assert_eq!(vida(e).as_secs_f32(), s);
        let forca = |idade| viva(e, (0.0, 0.0), (1.0, 1.0), idade, 10.0, 0xFF0000).cor >> 24;
        assert!(forca(0.0) > 200 && forca(s * 0.99) < 10 && forca(s + 1.0) == 0);
        assert!(forca(s * 0.8) < forca(s * 0.6), "some aos poucos");
        let mut r = Riscos::default();
        r.vivas.push(Viva { a: (0.0, 0.0), b: (1.0, 1.0), em: agora, efeito: e });
        assert!(r.envelhecer(agora + Duration::from_secs_f32(s - 0.05)) && r.vivas.len() == 1);
        assert!(r.envelhecer(agora + Duration::from_secs_f32(s + 0.05)) && r.vivas.is_empty());
        assert!(!r.envelhecer(agora + Duration::from_secs(9)), "nada mais a refazer");
    }
}

#[test]
fn limpar_no_quadro_preserva_o_resto() {
    let risco = Pedaco { a: (1.0, 1.0), b: (2.0, 2.0), grossura: 3.0, cor: opaca(0) };
    let mut r = Riscos::default();
    assert!(!r.ficam());
    r.marca.riscar(risco);
    r.quadro.riscar(risco);
    r.borroes.push((ret(0.0, 0.0, 9.0, 9.0), None));
    r.limpar(true);
    assert!(r.quadro.vazia() && !r.marca.vazia() && r.ficam());
    r.marca.limpar();
    assert!(r.ficam(), "o borrão continua");
    r.limpar(false);
    assert!(!r.ficam());
}

// O que vai para cada monitor

fn cena(efeito: Option<u8>, apoio: Option<Apoio>) -> Cena {
    Cena { efeito, apoio, preta: false, fixo: false, fica: true, na_foto: false, config: Config::default() }
}

struct Palco {
    r: Riscos,
    f: Fontes,
    foto: Imagem,
    agora: Instant,
}

impl Palco {
    fn novo() -> Self {
        Palco { r: Riscos::default(), f: Fontes::novas(), foto: listras(300, 200, 7), agora: Instant::now() }
    }

    fn quadro(&self, c: &Cena, ponto: Option<(f32, f32)>, trecho: Option<Ret>, falta: u64) -> Desenhado {
        let dica = c.apoio.map(|_| "Uma ajuda".to_string());
        Desenhado::novo(c.clone(), ponto, trecho, falta, dica, &self.r)
    }

    /// Pinta só o que mudou de `antes` para `d`.
    fn pintar(&mut self, pontos: &mut [u32], antes: &Option<Desenhado>, d: &Desenhado) {
        let mut t = Tela::nova(pontos, 300, 200, 1.0);
        if let Some(r) = d.diferenca(antes, &self.r) {
            t.cortar(r);
        }
        let onda = Some(self.agora - Duration::from_millis(300));
        palco::pintar(&mut t, &mut self.f, d, &mut self.r, Some(&self.foto), onda, self.agora);
    }

    fn inteiro(&mut self, d: &Desenhado) -> Vec<u32> {
        let mut pontos = vec![0; 300 * 200];
        self.pintar(&mut pontos, &None, d);
        pontos
    }
}

#[test]
fn palco_redesenhado_aos_poucos_fica_igual() {
    let efeitos = (0..EFEITOS.len() as u8).map(|e| cena(Some(e), None));
    let apoios = APOIOS.into_iter().map(|a| cena(None, Some(a)));
    for c in efeitos.chain(apoios).chain([cena(None, None)]) {
        let (mut p, mut s) = (Palco::novo(), Sorte(7));
        let (mut antes, mut pontos) = (None, vec![0; 300 * 200]);
        let mut ultimo = (150.0, 100.0);
        for passo in 0..40 {
            let novo = ((s.novo() % 300) as f32, (s.novo() % 200) as f32);
            match c.apoio {
                Some(a @ (Apoio::Marcar | Apoio::Quadro)) => {
                    let (grossura, cor) = ponta(a == Apoio::Quadro, 10, 0xFFE000);
                    let folha = if a == Apoio::Quadro { &mut p.r.quadro } else { &mut p.r.marca };
                    folha.riscar(Pedaco { a: ultimo, b: novo, grossura, cor });
                    if passo == 30 {
                        folha.limpar();
                    }
                }
                Some(Apoio::Borrao) if passo % 9 == 8 => p.r.borroes.push((ret(novo.0, 20.0, 40.0, 30.0), None)),
                None if passo % 3 == 0 => p.r.vivas.push(Viva { a: ultimo, b: novo, em: p.agora, efeito: TINTA }),
                None if passo % 10 == 5 => p.r.vivas.clear(),
                _ => {}
            }
            ultimo = novo;
            // De vez em quando o ponteiro sai deste monitor.
            let ponto = (passo % 7 != 6).then_some(novo);
            let trecho = (c.apoio == Some(Apoio::Borrao)).then(|| ret(10.0, 10.0, novo.0, novo.1));
            let d = p.quadro(&c, ponto, trecho, passo / 4);
            p.pintar(&mut pontos, &antes, &d);
            assert!(pontos == p.inteiro(&d), "{:?} {:?}, passo {passo}", c.efeito, c.apoio);
            antes = Some(d);
        }
    }
}

#[test]
fn borrao_esconde_em_todos_os_efeitos_e_na_foto() {
    let mut p = Palco::novo();
    let area = ret(100.0, 50.0, 80.0, 60.0);
    p.r.borroes.push((area, Some(Foto::Mosaico.preparar(listras(300, 200, 3)))));
    let mut cenas: Vec<_> = (0..EFEITOS.len() as u8).map(|e| cena(Some(e), None)).collect();
    cenas.extend(APOIOS.map(|a| cena(None, Some(a))));
    cenas.push(cena(None, None));
    cenas.push(Cena { na_foto: true, ..cena(Some(LUPA), None) });
    cenas.push(Cena { na_foto: true, ..cena(None, Some(Apoio::Borrao)) });
    for c in cenas {
        let d = p.quadro(&c, Some((140.0, 80.0)), None, 5);
        let t = p.inteiro(&d);
        // Nada do que está embaixo passa: todos os pontos do trecho são opacos.
        let vazou = (0..300 * 200).any(|i| {
            area.contem((i % 300) as f32 + 0.5, (i / 300) as f32 + 0.5) && t[i] >> 24 != 255
        });
        assert!(!vazou, "{:?} {:?} {}", c.efeito, c.apoio, c.na_foto);
        // Enquanto a foto não vem, não aparece mais nada: um efeito sairia nela.
        if c.na_foto {
            assert!((0..300 * 200).all(|i| t[i] == 0 || area.contem((i % 300) as f32 + 0.5, (i / 300) as f32 + 0.5)));
        }
    }
}

#[test]
fn telas_inteiras_cobrem_tudo() {
    let mut p = Palco::novo();
    for (c, cor) in [
        (Cena { preta: true, ..cena(None, None) }, 0xFF00_0000),
        (cena(None, Some(Apoio::Branca)), 0xFFFF_FFFF),
        (cena(None, Some(Apoio::Quadro)), 0xFFFF_FFFF),
        (cena(None, Some(Apoio::Contagem)), opaca(0x16181D)),
    ] {
        let d = Desenhado::novo(c, None, None, 65, None, &p.r);
        let t = p.inteiro(&d);
        assert!(t.iter().all(|p| p >> 24 == 255));
        assert_eq!(t[2 * 300 + 2], cor);
        // Quem cobre a tela segura o mouse; só com riscos, os cliques passam.
        assert!(d.cena.segura_o_mouse());
    }
    assert!(!cena(None, None).segura_o_mouse());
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

    /// As barras de arrastar à vista, de cima para baixo.
    fn barras(&mut self) -> Vec<Medida> {
        let mut achadas = vec![];
        for y in (0..self.h).step_by(6) {
            self.j.mover(Some((420.0, y as f32)));
            if let (_, Some((Acao::Barra(m), _))) = self.j.apertar(&self.v) {
                if !achadas.contains(&m) {
                    achadas.push(m);
                }
            }
            self.j.soltar(&self.v);
        }
        achadas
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
    for apoio in APOIOS {
        assert!(vistas.contains(&Acao::Apoio(apoio)), "{apoio:?}");
    }
    assert!(!vistas.contains(&Acao::Limpar), "não há o que limpar");
    a.v.riscado = true;
    a.v.config.apoios = Apoio::Quadro.bit();
    a.desenhar();
    let vistas = a.acoes();
    assert!(vistas.contains(&Acao::Limpar) && vistas.contains(&Acao::Apoio(Apoio::Quadro)));
    assert!(!vistas.contains(&Acao::Apoio(Apoio::Branca)), "só os marcados");

    a.h = 1700;
    a.v.config = Config { efeito: CAIXA, ..Config::default() };
    a.j.trocar_aba(1);
    a.desenhar();
    let vistas = a.acoes();
    for e in 0..EFEITOS.len() as u8 {
        assert!(vistas.contains(&Acao::Marcar(e)) && vistas.contains(&Acao::Efeito(e)), "{}", EFEITOS[e as usize]);
    }
    for apoio in APOIOS {
        assert!(vistas.contains(&Acao::MarcarApoio(apoio)), "{apoio:?}");
    }
    for certa in [Acao::Cor(0x00D020), Acao::Cursor, Acao::Contorno] {
        assert!(vistas.contains(&certa), "{certa:?}");
    }
    assert_eq!(a.barras(), [Medida::Tamanho, Medida::Escuridao, Medida::Pausa]);
    // Sem nenhum marcado a lista continua lá, para marcar de novo.
    a.v.config = Config { efeitos: 0, apoios: 0, ..Config::default() };
    a.desenhar();
    let vistas = a.acoes();
    assert!(vistas.contains(&Acao::Marcar(HOLOFOTE)) && vistas.contains(&Acao::MarcarApoio(Apoio::Marcar)));
    assert_eq!(a.barras(), []);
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
    let y = (300..880).find(|y| {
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
    let mudou = (0..40).any(|_| {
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
