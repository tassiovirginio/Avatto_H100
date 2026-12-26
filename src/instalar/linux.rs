//! Instala e remove o aplicativo na pasta pessoal. Só a permissão do receptor pede senha.

use crate::config::{pasta_base, pasta_xdg};
use crate::APP_ID;
use std::ffi::OsString;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{env, fs};

const REGRA: &str = include_str!("../../dados/70-h100-apresentador.rules");
const ONDE_REGRA: &str = "/etc/udev/rules.d/70-h100-apresentador.rules";
const ICONE: &str = include_str!("../../dados/io.h100.Apresentador.svg");
const ATALHO: &str = include_str!("../../dados/io.h100.Apresentador.desktop");

struct Lugares {
    programa: PathBuf,
    atalho: PathBuf,
    icone: PathBuf,
    /// Pasta da versão antiga, em Python.
    antiga: PathBuf,
}

fn lugares() -> io::Result<Lugares> {
    let casa = env::var_os("HOME").filter(|h| !h.is_empty());
    let casa = PathBuf::from(casa.ok_or(io::Error::other("a variável HOME está vazia"))?);
    let dados = pasta_xdg("XDG_DATA_HOME", ".local/share");
    Ok(Lugares {
        programa: casa.join(".local/bin/h100-apresentador"),
        atalho: dados.join(format!("applications/{APP_ID}.desktop")),
        icone: dados.join(format!("icons/hicolor/scalable/apps/{APP_ID}.svg")),
        antiga: dados.join("h100-apresentador"),
    })
}

fn autostart() -> PathBuf {
    pasta_base().join(format!("autostart/{APP_ID}.desktop"))
}

/// O AppImage de onde este programa abriu. A pasta em que ele roda some ao fechar, por isso o
/// atalho precisa do arquivo. As variáveis só valem se forem nossas: podem vir de outro AppImage.
fn appimage_de(eu: &Path, pasta: Option<OsString>, arquivo: Option<OsString>) -> Option<PathBuf> {
    let pasta = PathBuf::from(pasta?);
    (pasta.is_absolute() && eu.starts_with(pasta)).then_some(PathBuf::from(arquivo?))
}

fn appimage() -> Option<PathBuf> {
    appimage_de(&env::current_exe().ok()?, env::var_os("APPDIR"), env::var_os("APPIMAGE"))
}

pub const RECEPTOR_FECHADO: &str = "Sem permissão para usar o receptor";

/// O que fazer quando o receptor não abre.
pub fn ajuda_do_receptor() -> &'static str {
    match appimage() {
        Some(_) => "No terminal, rode este AppImage com --liberar e reconecte o receptor",
        None => "Rode h100-apresentador --instalar e reconecte o receptor",
    }
}

pub fn autostart_ligado() -> bool {
    autostart().exists()
}

pub fn mudar_autostart(ligar: bool) -> io::Result<()> {
    if !ligar {
        return apagar(&autostart());
    }
    let programa = appimage().map_or_else(env::current_exe, Ok)?;
    gravar(&autostart(), &format!(
        "[Desktop Entry]\nType=Application\nName=Apresentador H100\nExec=\"{}\" --fundo\nIcon={APP_ID}\n",
        programa.display()
    ))
}

fn gravar(onde: &Path, texto: &str) -> io::Result<()> {
    fs::create_dir_all(onde.parent().unwrap())?;
    fs::write(onde, texto)
}

fn apagar(onde: &Path) -> io::Result<()> {
    match fs::remove_file(onde) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// A versão em Python também responderia ao receptor; pede para ela sair.
fn encerrar_antiga(pasta: &Path) {
    let programa = pasta.join("h100-apresentador");
    let aberta = fs::read_dir("/proc").into_iter().flatten().flatten().any(|p| {
        let c = fs::read(p.path().join("cmdline")).unwrap_or_default();
        let c = String::from_utf8_lossy(&c);
        c.contains("python3") && c.contains("/h100-apresentador\0")
    });
    if aberta && programa.exists() {
        let _ = Command::new(programa).args(["--fazer", "encerrar"]).status();
    }
}

fn como_administrador(comando: &str, entrada: &str) -> io::Result<()> {
    let mut p = Command::new("sudo").args(["sh", "-c", comando]).stdin(Stdio::piped()).spawn()?;
    p.stdin.take().unwrap().write_all(entrada.as_bytes())?;
    if p.wait()?.success() { Ok(()) } else { Err(io::Error::other("o comando com senha falhou")) }
}

fn permitir_receptor() -> io::Result<()> {
    if fs::read_to_string(ONDE_REGRA).ok().as_deref() == Some(REGRA) {
        return Ok(());
    }
    println!("Agora a permissão do receptor USB. O sistema vai pedir sua senha.");
    let comando = format!(
        "cat > {ONDE_REGRA} && chmod 644 {ONDE_REGRA} && udevadm control --reload && \
         udevadm trigger --subsystem-match=hidraw"
    );
    como_administrador(&comando, REGRA)
}

/// Para usar sem instalar, como no AppImage.
pub fn liberar() -> io::Result<()> {
    permitir_receptor()?;
    println!("Receptor liberado. Reconecte-o à porta USB.");
    Ok(())
}

pub fn instalar(com_senha: bool) -> io::Result<()> {
    let l = lugares()?;
    encerrar_antiga(&l.antiga);
    let eu = env::current_exe()?;
    fs::create_dir_all(l.programa.parent().unwrap())?;
    if fs::canonicalize(&l.programa).ok() != fs::canonicalize(&eu).ok() {
        // Troca de uma vez, mesmo que haja uma versão aberta.
        let novo = l.programa.with_extension("novo");
        fs::copy(&eu, &novo)?;
        fs::rename(novo, &l.programa)?;
    }
    if l.antiga.join("h100/protocolo.py").exists() {
        fs::remove_dir_all(&l.antiga)?;
    }
    gravar(&l.icone, ICONE)?;
    gravar(&l.atalho, &ATALHO.replace("@PROGRAMA@", &format!("\"{}\"", l.programa.display())))?;
    println!("Programa instalado em {}", l.programa.display());
    if com_senha {
        permitir_receptor()?;
    }
    println!("Pronto. Reconecte o receptor USB e abra \"Apresentador H100\" pelo menu.");
    Ok(())
}

pub fn remover(com_senha: bool) -> io::Result<()> {
    let l = lugares()?;
    for f in [&l.programa, &l.atalho, &l.icone, &autostart()] {
        apagar(f)?;
    }
    if com_senha && Path::new(ONDE_REGRA).exists() {
        como_administrador(&format!("rm -f {ONDE_REGRA}"), "")?;
    }
    println!("Removido. Suas preferências ficaram em ~/.config/h100-apresentador.");
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn so_reconhece_o_proprio_appimage() {
        let v = |t: &str| Some(OsString::from(t));
        let eu = Path::new("/tmp/.mount_h100ab/usr/bin/h100-apresentador");
        let arquivo = v("/casa/h100.AppImage");
        assert_eq!(appimage_de(eu, v("/tmp/.mount_h100ab"), arquivo.clone()), Some("/casa/h100.AppImage".into()));
        // Aberto por um terminal que também é AppImage: as variáveis são dele.
        assert_eq!(appimage_de(eu, v("/tmp/.mount_h100"), arquivo.clone()), None);
        assert_eq!(appimage_de(eu, v(""), arquivo.clone()), None);
        assert_eq!(appimage_de(eu, None, arquivo), None);
        assert_eq!(appimage_de(eu, v("/tmp/.mount_h100ab"), None), None);
    }
}
