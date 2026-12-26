//! O desenho do ícone e o menu dele, iguais em todos os sistemas.

use h100_apresentador::bandeja::{desenho, Estado, Pedido};
use h100_apresentador::controle::Apoio;

#[test]
fn itens_do_menu() {
    let textos = |e: &Estado| e.itens().into_iter().map(|i| i.1).collect::<Vec<_>>();
    let mut e = Estado { minutos: 20, ..Estado::default() };
    assert_eq!(textos(&e), ["Abrir a janela", "Tela preta", "Iniciar o tempo (20 min)", "", "Encerrar"]);
    (e.preta, e.riscado, e.faltam) = (true, true, Some(3));
    e.apoios = vec![(Apoio::Quadro, false), (Apoio::Contagem, true)];
    assert_eq!(textos(&e), [
        "Abrir a janela", "Sair da tela preta", "Quadro branco", "Sair: contagem da pausa", "Limpar riscos",
        "Parar o tempo", "", "Encerrar",
    ]);
    let itens = e.itens();
    let mut numeros: Vec<_> = itens.iter().map(|i| i.0).collect();
    numeros.sort();
    numeros.dedup();
    assert_eq!(numeros.len(), itens.len(), "cada item tem o seu número");
    assert!(numeros[0] > 0, "zero é fechar sem escolher");
    for (_, texto, pedido) in &itens {
        assert_eq!(texto.is_empty(), pedido.is_none(), "só a linha não faz nada");
    }
    assert_eq!(itens[2].2, Some(Pedido::Apoio(Apoio::Quadro)));
    assert_eq!(itens.last().unwrap().2, Some(Pedido::Encerrar));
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
