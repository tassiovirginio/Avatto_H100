//! O que só existe no Windows: a lista de aparelhos, a porta e a abertura automática.
#![cfg(windows)]

use h100_apresentador::instalar::{autostart_ligado, mudar_autostart};
use h100_apresentador::usb::{self, Formato};
use std::process::Command;

#[test]
fn abre_junto_com_o_computador() {
    const CHAVE: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    let reg = |opcoes: &[&str]| {
        let s = Command::new("reg").args(opcoes).output().unwrap();
        s.status.success().then(|| String::from_utf8_lossy(&s.stdout).into_owned())
    };
    if autostart_ligado() || reg(&["query", CHAVE, "/v", "Apresentador H100"]).is_some() {
        return eprintln!("pulado: já está ligado neste computador");
    }
    mudar_autostart(true).unwrap();
    let ligado = autostart_ligado();
    let guardado = reg(&["query", CHAVE, "/v", "Apresentador H100"]);
    // O que o Gerenciador de Tarefas guarda quando a pessoa desliga por lá.
    const POR_LA: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
    reg(&["add", POR_LA, "/v", "Apresentador H100", "/t", "REG_BINARY", "/d", "030000000000000000000000", "/f"]).unwrap();
    let desligado_por_la = !autostart_ligado();
    mudar_autostart(true).unwrap();
    let ligado_de_novo = autostart_ligado();
    mudar_autostart(false).unwrap();
    assert!(ligado && desligado_por_la && ligado_de_novo && !autostart_ligado());
    let eu = std::env::current_exe().unwrap();
    assert!(guardado.unwrap().contains(&format!("\"{}\" --fundo", eu.display())), "o caminho entre aspas");
    mudar_autostart(false).unwrap(); // desligar o que já está desligado não é erro
}

#[test]
fn le_a_lista_de_aparelhos() {
    let todos = usb::caminhos();
    for c in &todos {
        println!("{}", c.display());
        assert!(c.to_string_lossy().starts_with(r"\\?\"), "{}", c.display());
    }
    if std::env::var_os("H100_TEM_HID").is_some() {
        assert!(!todos.is_empty());
    }
    assert_eq!(usb::procurar(0xFFFF, 0xFFFF, 0xFF00), None);
}

#[test]
fn porta_avisa_quando_o_receptor_sai() {
    let formato = Formato { entrada_numerada: true, id_saida: 0, bytes_saida: 8 };
    let (ponta, mut porta) = usb::par(formato).unwrap();
    assert_eq!(porta.ler().unwrap(), None);
    ponta.enviar(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
    assert_eq!(porta.ler().unwrap(), Some(vec![1, 2, 3, 4, 5, 6, 7, 8, 9]), "sem o número da frente");
    assert_eq!(porta.ler().unwrap(), None);
    porta.escrever(&[7; 8]).unwrap();
    let mut b = [0; 64];
    assert_eq!(ponta.receber(&mut b), Some(9));
    assert_eq!(b[..9], [0, 7, 7, 7, 7, 7, 7, 7, 7], "o número vai na frente");
    drop(ponta);
    assert!(porta.ler().is_err());
    assert!(porta.escrever(&[7; 8]).is_err());
}
