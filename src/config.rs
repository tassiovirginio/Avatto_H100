//! Preferências guardadas em ~/.config/h100-apresentador/config.json.

use std::path::PathBuf;
use std::{env, fs, io};

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub efeito: u8,
    pub tamanho: u8,
    pub escuridao: u8,
    pub zoom: f32,
    /// 0xRRGGBB
    pub cor: u32,
    /// Mostrar a seta do mouse durante um efeito. O nome guardado mudou na 0.3, quando o
    /// padrão passou a ser esconder.
    pub cursor: bool,
    pub velocidade: u8,
    pub antiperda: bool,
    pub minutos: u8,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            efeito: 0, tamanho: 40, escuridao: 70, zoom: 2.0, cor: 0xFF2020, cursor: false,
            velocidade: 50, antiperda: false, minutos: 20,
        }
    }
}

pub fn pasta_base() -> PathBuf {
    pasta_xdg("XDG_CONFIG_HOME", ".config")
}

/// Uma pasta padrão do sistema: a da variável, ou a de sempre dentro da pasta pessoal.
pub fn pasta_xdg(variavel: &str, padrao: &str) -> PathBuf {
    match env::var_os(variavel).filter(|v| !v.is_empty()) {
        Some(v) => v.into(),
        None => PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(padrao),
    }
}

/// Devolve o valor de `nome` num objeto JSON simples, sem as aspas.
pub fn valor_json<'a>(texto: &'a str, nome: &str) -> Option<&'a str> {
    let chave = format!("\"{nome}\"");
    let resto = texto[texto.find(&chave)? + chave.len()..].trim_start();
    let resto = resto.strip_prefix(':')?.trim_start();
    if let Some(t) = resto.strip_prefix('"') {
        return Some(&t[..t.find('"')?]);
    }
    Some(resto[..resto.find([',', '}', '\n']).unwrap_or(resto.len())].trim())
}

impl Config {
    /// Aproveita o que fizer sentido e usa o padrão no resto.
    pub fn ler(texto: &str) -> Self {
        let p = Config::default();
        let numero = |nome, padrao: f32, menor, maior| {
            valor_json(texto, nome)
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .map_or(padrao, |v| v.clamp(menor, maior))
        };
        let inteiro = |nome, padrao: u8, menor, maior| {
            numero(nome, padrao as f32, menor as f32, maior as f32) as u8
        };
        let chave = |nome, padrao| {
            valor_json(texto, nome).and_then(|v| v.parse().ok()).unwrap_or(padrao)
        };
        Config {
            efeito: inteiro("efeito", p.efeito, 0, 2),
            tamanho: inteiro("tamanho", p.tamanho, 0, 100),
            escuridao: inteiro("escuridao", p.escuridao, 10, 95),
            zoom: numero("zoom", p.zoom, 1.5, 4.0),
            cor: valor_json(texto, "cor")
                .and_then(|v| v.strip_prefix('#'))
                .filter(|v| v.len() == 6)
                .and_then(|v| u32::from_str_radix(v, 16).ok())
                .unwrap_or(p.cor),
            cursor: chave("mostrar_seta", p.cursor),
            velocidade: inteiro("velocidade", p.velocidade, 0, 100),
            antiperda: chave("antiperda", p.antiperda),
            minutos: inteiro("minutos", p.minutos, 1, 199),
        }
    }

    pub fn escrever(&self) -> String {
        format!(
            "{{\n  \"efeito\": {},\n  \"tamanho\": {},\n  \"escuridao\": {},\n  \"zoom\": {:?},\n  \
             \"cor\": \"#{:06x}\",\n  \"mostrar_seta\": {},\n  \"velocidade\": {},\n  \
             \"antiperda\": {},\n  \"minutos\": {}\n}}\n",
            self.efeito, self.tamanho, self.escuridao, self.zoom, self.cor, self.cursor,
            self.velocidade, self.antiperda, self.minutos
        )
    }

    pub fn carregar() -> Self {
        fs::read_to_string(arquivo()).map(|t| Config::ler(&t)).unwrap_or_default()
    }

    pub fn salvar(&self) -> io::Result<()> {
        let destino = arquivo();
        fs::create_dir_all(destino.parent().unwrap())?;
        let novo = destino.with_extension("novo");
        fs::write(&novo, self.escrever())?;
        fs::rename(novo, destino)
    }
}

fn arquivo() -> PathBuf {
    pasta_base().join("h100-apresentador/config.json")
}
