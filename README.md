# Apresentador H100

Aplicativo para usar o passador de slides H100 no Linux com **Wayland e Niri** e no **Windows 10 e 11**.
Não é oficial e não tem vínculo com o fabricante.

Escrito em Rust. É um arquivo só: não precisa instalar biblioteca nem outro programa.

![Janela do aplicativo, com os botões de slides e o tempo](telas/aba-apresentar.png)

![Os efeitos sobre um slide](telas/efeitos.png)

## Instalar no Linux

1. Baixe o pacote em [Releases](https://github.com/tassiovirginio/Avatto_H100/releases/latest),
   extraia e abra um terminal na pasta.
2. Rode `./h100-apresentador --instalar`. A senha é só para liberar o receptor USB.
3. Reconecte o receptor e abra "Apresentador H100" pelo menu.

Se a versão 0.1, em Python, estiver instalada, esta toma o lugar dela e mantém suas preferências.

Para remover: `~/.local/bin/h100-apresentador --remover`.

### Sem instalar, com o AppImage

1. Baixe o arquivo `.AppImage` em Releases e deixe-o em uma pasta fixa.
2. Rode uma vez, no terminal, para poder abrir o arquivo e liberar o receptor USB:

   ```
   chmod +x h100-apresentador-*.AppImage
   ./h100-apresentador-*.AppImage --liberar
   ```
3. Reconecte o receptor e abra o arquivo com dois cliques.

Ele aceita as mesmas opções do programa, inclusive `--instalar`. Se mudar o arquivo de lugar,
desligue e ligue de novo "Abrir junto com o computador".

Se aparecer um erro sobre FUSE, instale o pacote `fuse3` ou use `--appimage-extract-and-run`.

Quer experimentar antes? `./h100-apresentador --simular` abre tudo sem instalar.

Sem o aparelho por perto? Clique em **Simular** para experimentar tudo.

## Usar no Windows

1. Baixe o arquivo `windows-x86_64.zip` em Releases e extraia em uma pasta fixa.
2. Feche o programa oficial do passador, se estiver aberto.
3. Conecte o receptor e abra `h100-apresentador.exe`. Não precisa instalar nem ter senha de administrador.

- **Aviso do Windows:** o programa não tem assinatura digital, então pode aparecer "O Windows
  protegeu o computador". Clique em "Mais informações" e em "Executar assim mesmo".
- **Ícone:** fica perto do relógio. Se não aparecer, clique na setinha para cima.
- **Atalhos:** `h100-apresentador.exe --fazer preta`, com as mesmas funções da lista abaixo.
- **Para remover:** desligue "Abrir junto com o computador", encerre e apague a pasta. As
  preferências ficam em `%APPDATA%\h100-apresentador`.

Precisa do Windows de 64 bits, versão 1703 ou mais nova. **Só foi testado no Wine**, que imita o
Windows: falta conferir em um Windows de verdade, com o aparelho.

## Botões do H100

| Botão | Clique | Segurar |
|---|---|---|
| Cima | slide anterior | tela preta |
| Baixo | próximo slide | iniciar ou sair da apresentação |
| Círculo | clique do mouse; duplo troca o efeito | mostra o efeito e move o ponteiro |
| Círculo + cima / baixo | | diminui / aumenta o efeito |
| Lateral | minutos restantes no visor | troca de janela |

Passar slides funciona mesmo com o aplicativo fechado: o receptor age como um teclado.

## Efeitos

Na aba **Efeitos**, cada um tem uma caixinha para ligar ou desligar. Clique no nome para ajustar.

![Lista de efeitos com caixinhas de marcar](telas/aba-efeitos.png)

**Do ponteiro.** Segure o círculo para usar. O clique duplo passa só pelos marcados.

| Efeito | O que faz |
|---|---|
| Holofote | escurece a tela e deixa um círculo aceso |
| Lupa | aumenta o que está sob o ponteiro |
| Laser | um ponto de luz |
| Faixa de leitura | deixa acesa só a linha na altura do ponteiro |
| Laser com rastro | ponto de luz com uma cauda que some em menos de 1 segundo |
| Tinta que some | risca, e o traço some em 4 segundos |
| Holofote retangular | como o holofote, em forma de caixa |
| Holofote com desfoque | embaça o resto da tela |
| Anel de destaque | um aro em volta do ponto, com uma onda ao abrir ou clicar |
| Cortina | cobre o slide do ponteiro para baixo |

**De tela.** Ligue pela aba Apresentar, pelo ícone na barra ou por um atalho.

| Efeito | O que faz | Para sair |
|---|---|---|
| Marca-texto | grifa por cima do slide; o grifo fica | botão direito |
| Quadro branco | folha com grade para riscar | botão direito |
| Tela branca | como a tela preta, só que clara | clique |
| Contagem da pausa | relógio grande, de 1 a 60 minutos | clique |
| Borrão de privacidade | arraste para esconder um trecho | botão direito cancela |

- **Riscar:** segure o botão esquerdo do mouse ou o círculo do H100.
- **Apagar:** o botão do meio limpa enquanto você risca. "Limpar riscos" apaga grifos e borrões.
- **Sair com o H100:** segure o botão de cima.

## Ícone na barra

![Menu do ícone na barra](telas/bandeja.png)

- **Clique:** abre a janela. **Botão direito:** abrir, tela preta, efeitos de tela, tempo e encerrar.
- **Ao passar o mouse:** situação do passador, bateria fraca e minutos restantes.
- **Cor:** azul conectado, cinza desconectado, laranja com bateria fraca.

O Niri não tem bandeja própria: o ícone aparece em uma barra que tenha, como a Waybar com o
módulo `tray`. Sem ela, o aplicativo funciona igual, só que sem ícone.

## Seta do mouse

Ela some enquanto um efeito aparece. Para mostrar, ligue "Mostrar a seta do mouse" na aba Efeitos.

## Atalhos no Niri (opcional)

No `~/.config/niri/config.kdl`, dentro de `binds`:

```
Mod+F9  { spawn "h100-apresentador" "--fazer" "preta"; }
Mod+F10 { spawn "h100-apresentador" "--fazer" "tempo"; }
Mod+F11 { spawn "h100-apresentador" "--fazer" "marcar"; }
Mod+F12 { spawn "h100-apresentador" "--fazer" "limpar"; }
```

Funções: `proximo`, `anterior`, `iniciar`, `sair`, `preta`, `tempo`, `testar`, `encerrar`,
`marcar`, `quadro`, `branca`, `contagem`, `borrao`, `limpar`.
Se o comando não for achado, use o caminho completo `~/.local/bin/h100-apresentador`.

Para abrir junto com o Niri, ligue "Abrir junto com o computador" na aba Aparelho ou use
`spawn-at-startup "h100-apresentador" "--fundo"`. Escolha só uma das duas.

## Limitações

- **Funcionou com um H100 real no Linux**, em teste feito pelo autor do projeto. As mensagens vêm da leitura do programa oficial.
- A lupa, o desfoque e o borrão usam uma foto da tela tirada ao abrir: um vídeo fica parado neles.
- Grifos e borrões ficam presos à tela, não ao slide: limpe antes de passar para o próximo.
- O borrão mostra o trecho original até você terminar de arrastar. Esconda antes de compartilhar.
- Enquanto um efeito aparece, os cliques não chegam aos slides.
- Não funciona no GNOME, que não permite desenhar por cima das janelas desse jeito.
  Sway, Hyprland e KDE aceitam o mesmo recurso, mas não foram testados.
- "Bright Gray" não aparece no manual nem no registro do aparelho; parece ser a cor. Para
  confirmar que é o mesmo modelo, rode `lsusb` e procure `0c45:8101`.
- O pacote é para Linux de 64 bits comum (x86_64). Para ARM, compile no próprio computador.
- O bipe do fim do tempo usa `pw-play`, `paplay` ou `aplay`, se houver um. Sem eles, só não há som.

## Se algo não funcionar

- "Sem permissão para usar o receptor": rode `h100-apresentador --instalar` e reconecte o receptor.
- Para ver os erros: encerre e rode `h100-apresentador` no terminal.

## E o Projecteur?

Ele também reconhece este receptor, e confirma o código `0c45:8101` e as teclas PageUp e
PageDown. A versão atual pede KDE Plasma 6.7 e trata o H100 como mouse e teclado comuns: não usa
visor, vibração nem aviso de bateria.

## Compilar

Só precisa do Rust. Não há dependências, então nada é baixado:

```
RUSTFLAGS="-C target-feature=+crt-static" cargo build --release
```

O programa fica em `target/release/h100-apresentador`.

## Gerar o AppImage

`empacotar/appimage.sh` baixa a parte que abre o AppImage, do projeto oficial, confere se é a
esperada e monta o arquivo. Precisa do `mksquashfs` (pacote `squashfs-tools`) e do `curl`.

```
empacotar/appimage.sh target/release/h100-apresentador
```

## Gerar o pacote do Windows

No Linux, com o alvo `x86_64-pc-windows-gnu` do Rust, o MinGW-w64 e o Python 3:

```
empacotar/windows.sh
```

## Testes

- `cargo test --release`: protocolo, regras, desenho, ícone e instalação, sem tela.
- `H100_APPIMAGE=/caminho/do.AppImage cargo test --release --test appimage`: confere o AppImage.
- `python3 testes/test_tela.py`: abre um Niri isolado. Só este teste precisa de gnome-shell,
  niri, grim e GTK 4 para Python. Com a Waybar instalada, testa também o ícone nela.

- `testes/test_windows.py`: abre a versão do Windows no Wine, em uma tela isolada. O começo do
  arquivo diz do que ele precisa.

As letras são da família Noto Sans, licença em `dados/LICENCA-LETRAS.txt`.

## Fontes

- Manual: https://spotlight.oss-cn-shenzhen.aliyuncs.com/Presenter/H100/Normal/help_H100_en.pdf
- Registro FCC 2AIWX-H100: https://fccid.io/2AIWX-H100/User-Manual/User-Manual-4015861
- Projecteur: https://github.com/gbin/Projecteur
- Detalhes das mensagens: `PROTOCOLO.md`
