//! O ícone da bandeja e as mensagens do D-Bus, sem precisar de uma barra.

use h100_apresentador::bandeja::{desenho, Estado, Pedido};
use h100_apresentador::controle::Apoio;
use h100_apresentador::dbus::{enderecos, qualquer, s, tabela, Mensagem, CHAMADA, V};

fn estado() -> Estado {
    Estado { situacao: "Passador conectado".into(), ligado: true, minutos: 20, ..Estado::default() }
}

fn chamada(interface: &str, membro: &str, corpo: Vec<V>) -> Mensagem {
    Mensagem {
        tipo: CHAMADA, serie: 7, interface: interface.into(), membro: membro.into(),
        caminho: "/x".into(), corpo, ..Mensagem::default()
    }
}

fn exemplo() -> Mensagem {
    let mut m = chamada("a.b", "C", vec![
        V::Y(9), V::I(-3), s("maçã"), V::B(true), V::O("/a/b".into()), V::G("a{sv}".into()),
        V::Outro('t', vec![1, 2, 3, 4, 5, 6, 7, 8]), V::Outro('n', vec![1, 0]),
        V::Bytes(vec![1, 2, 3]), V::Lista("(iv)".into(), vec![]),
        V::Lista("(iv)".into(), vec![V::Grupo(vec![V::I(1), qualquer(V::U(2))])]),
        tabela([("um", V::I(1)), ("dois", tabela([("tres", s(""))]))]),
    ]);
    (m.de, m.para, m.resposta_a, m.erro) = (":1.2".into(), "x.y".into(), 8, "e.f".into());
    m
}

#[test]
fn mensagem_conhecida_byte_a_byte() {
    let mut m = chamada("", "Oi", vec![s("a")]);
    m.serie = 1;
    let certo = b"l\x01\x00\x01\x06\x00\x00\x00\x01\x00\x00\x00\x27\x00\x00\x00\
        \x01\x01o\x00\x02\x00\x00\x00/x\x00\x00\x00\x00\x00\x00\
        \x03\x01s\x00\x02\x00\x00\x00Oi\x00\x00\x00\x00\x00\x00\
        \x08\x01g\x00\x01s\x00\x00\
        \x01\x00\x00\x00a\x00";
    assert_eq!(m.em_bytes(), certo);
}

#[test]
fn mensagens_vao_e_voltam_mesmo_aos_pedacos() {
    let m = exemplo();
    let bytes = [m.em_bytes(), m.em_bytes()].concat();
    let (mut b, mut lidas) = (vec![], vec![]);
    for x in bytes {
        b.push(x);
        lidas.extend(Mensagem::tirar(&mut b).unwrap());
    }
    assert_eq!(lidas, [m.clone(), m]);
    assert!(b.is_empty());
}

#[test]
fn mensagem_estragada_nao_derruba() {
    let certa = exemplo().em_bytes();
    for i in 0..certa.len() {
        for x in [0, 1, 0x7F, 0xFF, b'a', b'(', b'v'] {
            let mut b = certa.clone();
            b[i] = x;
            let _ = Mensagem::tirar(&mut b);
        }
    }
    // Uma lista dentro da outra, sem fim.
    let mut fundo = V::I(1);
    for _ in 0..60 {
        fundo = qualquer(fundo);
    }
    assert!(Mensagem::tirar(&mut chamada("a.b", "C", vec![fundo]).em_bytes()).is_err());
}

#[test]
fn acha_o_endereco_do_barramento() {
    let e = enderecos("tcp:host=x;unix:abstract=/tmp/a,guid=1;unix:path=/run/user/1/b%20c");
    assert_eq!(e.len(), 2);
    assert!(e[0].as_pathname().is_none());
    assert_eq!(e[1].as_pathname().unwrap().to_str(), Some("/run/user/1/b c"));
    assert!(enderecos("unix:path=%2").is_empty());
}

#[test]
fn menu_tem_os_itens_e_devolve_os_pedidos() {
    let menu = |e: &Estado| {
        let c = chamada("com.canonical.dbusmenu", "GetLayout", vec![
            V::I(0), V::I(-1), V::Lista("s".into(), vec![])]);
        let (corpo, _) = e.responder(&c).unwrap();
        assert_eq!(corpo.iter().map(V::tipo).collect::<String>(), "u(ia{sv}av)");
        format!("{:?}", corpo[1])
    };
    let mut e = estado();
    for t in ["Abrir a janela", "\"Tela preta\"", "Iniciar o tempo (20 min)", "separator", "Encerrar"] {
        assert!(menu(&e).contains(t), "{t}");
    }
    (e.preta, e.faltam) = (true, Some(3));
    for t in ["Sair da tela preta", "Parar o tempo"] {
        assert!(menu(&e).contains(t), "{t}");
    }
    let clicar = |id, tipo: &str| {
        let c = vec![V::I(id), s(tipo), qualquer(V::I(0)), V::U(0)];
        e.responder(&chamada("com.canonical.dbusmenu", "Event", c)).unwrap().1
    };
    assert_eq!(clicar(1, "clicked"), [Pedido::Abrir]);
    assert_eq!(clicar(2, "clicked"), [Pedido::Preta]);
    assert_eq!(clicar(3, "clicked"), [Pedido::Tempo]);
    assert_eq!(clicar(5, "clicked"), [Pedido::Encerrar]);
    assert_eq!(clicar(12, "clicked"), [], "um efeito de tela desmarcado não está no menu");
    for (id, tipo) in [(5, "hovered"), (4, "clicked"), (0, "clicked"), (99, "clicked")] {
        assert_eq!(clicar(id, tipo), []);
    }
}

#[test]
fn menu_tem_os_efeitos_de_tela_marcados() {
    let mut e = estado();
    let texto = |e: &Estado, metodo: &str, corpo| {
        format!("{:?}", e.responder(&chamada("com.canonical.dbusmenu", metodo, corpo)).unwrap().0)
    };
    let menu = |e: &Estado| texto(e, "GetLayout", vec![V::I(0), V::I(-1), V::Lista("s".into(), vec![])]);
    assert!(!menu(&e).contains("Quadro branco") && !menu(&e).contains("Limpar riscos"));
    e.apoios = vec![(Apoio::Quadro, false), (Apoio::Contagem, true)];
    e.riscado = true;
    for t in ["\"Quadro branco\"", "Sair: contagem da pausa", "Limpar riscos"] {
        assert!(menu(&e).contains(t), "{t}");
    }
    let todos = texto(&e, "GetGroupProperties", vec![V::Lista("i".into(), vec![]), V::Lista("s".into(), vec![])]);
    assert!(todos.contains("Quadro branco") && todos.contains("Encerrar"));
    let clicar = |id| {
        let c = vec![V::I(id), s("clicked"), qualquer(V::I(0)), V::U(0)];
        e.responder(&chamada("com.canonical.dbusmenu", "Event", c)).unwrap().1
    };
    assert_eq!(clicar(10 + Apoio::Quadro as i32), [Pedido::Apoio(Apoio::Quadro)]);
    assert_eq!(clicar(6), [Pedido::Limpar]);
    assert_eq!(clicar(10 + Apoio::Branca as i32), []);
}

#[test]
fn icone_conta_como_esta_o_passador() {
    let ler = |e: &Estado, nome: &str| {
        let c = chamada("org.freedesktop.DBus.Properties", "Get",
                        vec![s("org.kde.StatusNotifierItem"), s(nome)]);
        e.responder(&c).map(|r| format!("{:?}", r.0))
    };
    let mut e = estado();
    let azul = ler(&e, "IconPixmap").unwrap();
    assert!(ler(&e, "ToolTip").unwrap().contains("Passador conectado"));
    assert!(ler(&e, "Status").unwrap().contains("Active"));
    (e.bateria_fraca, e.faltam) = (true, Some(1));
    assert!(ler(&e, "Status").unwrap().contains("NeedsAttention"));
    assert_ne!(ler(&e, "IconPixmap").unwrap(), azul);
    assert_eq!(e.detalhe(), "Passador conectado\nBateria fraca: carregue o passador\nFalta 1 min");
    e.ligado = false;
    assert!(ler(&e, "Status").unwrap().contains("Active"));
    assert_eq!(ler(&e, "NaoExiste"), None);
    assert!(e.responder(&chamada("a.b", "C", vec![])).is_none());
    assert!(e.responder(&chamada("com.canonical.dbusmenu", "GetLayout", vec![])).is_none());
}

#[test]
fn desenho_do_icone() {
    for n in [22, 64] {
        let d = desenho(n, 0x1C63C4);
        assert_eq!(d.len(), n * n);
        assert_eq!(d[0] >> 24, 0, "canto transparente");
        assert_eq!(d[n * (n / 2) + n / 2], 0xFFFF_FFFF, "centro branco");
        assert_eq!(d[n * (n / 2) + n / 8], 0xFF1C_63C4, "borda azul");
    }
}
