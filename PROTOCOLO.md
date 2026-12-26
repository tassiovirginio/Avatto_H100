# Como o H100 conversa com o computador

Fatos obtidos lendo o programa oficial (Windows 1.0.0.9 e a versão de Mac), sem executá-lo,
para que os dois possam funcionar juntos. Nenhum código do fabricante foi copiado.
**O aplicativo funcionou com um H100 real**, mas as mensagens não foram conferidas uma a uma.

Receptor USB `0c45:8101`, página de uso HID `0xFF00`. Páginas e mouse chegam por interfaces
comuns de teclado (PageUp/PageDown) e mouse; o resto passa pelas mensagens abaixo.

## Do receptor para o computador (9 bytes, d0 a d8)

- Chave = `~d3` girado 4 bits. Aplicar XOR com a chave em todos os outros bytes; `d3` passa a ser a chave.
- `d8` = soma de d0 a d7, módulo 256.
- `d0`: `A5` = chamada, o computador responde. `A6` com bit 0 de `d5` = tela preta. Outros = botões.
- Botões = `(d2 & 15) << 4 | (d1 & 15)`. Em d1 e d2, a metade alta é cópia de conferência da baixa.
- `d4`: significado desconhecido.

| Bit | Significado |
|---|---|
| 01 | círculo segurado: mostra o efeito |
| 02 | próximo efeito |
| 08 | mantém o efeito depois de soltar |
| 10 | bateria fraca |
| 20 | vibração recebida |
| 40 / 80 | aumentar / diminuir |

Três segundos sem mensagem: passador desligado.

## Do computador para o receptor (8 bytes, depois do número do relatório)

| Byte | Conteúdo |
|---|---|
| b0 | `5A` |
| b1 | vibrar × 2 + tempo ligado |
| b2 | efeito (0 holofote, 1 lupa, 2 laser), + `10` se mantido |
| b3 | minutos restantes |
| b4 | velocidade do ponteiro, 0 a 100 |
| b5 | 0 |
| b6 | máscara invertida (`~t`) |
| b7 | soma de b0 a b5 |

b0 a b5 e b7 levam XOR com a máscara `t`. A versão de Mac usa efeito + 1 em b2 e 1 em b5;
este aplicativo segue a de Windows.
