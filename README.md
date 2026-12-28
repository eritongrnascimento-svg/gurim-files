# Gurim Files (beta)

Gerenciador de arquivos do Gurim OS, escrito em Rust com GTK 4. Não depende do KDE.

**Fork do [Colunas](https://github.com/fabriciopolito/colunas), de Fabricio Polito** (licença MIT). O Colunas deu origem a este projeto, com a navegação em colunas; esta versão foi reescrita com GTK 4.

![Modo Tradicional](capturas/1-tradicional.png)

**É uma versão de testes e é opcional.** Ela não troca nem remove o gerenciador de arquivos que você já usa. Se quiser abrir as pastas com o Gurim Files, ligue a opção em *Configurações → Modos e pastas*; desligar devolve tudo como era.

## Instalar

Com o [repositório do Gurim OS](https://github.com/eritongrnascimento-svg/gurim-apt) no sistema, pela Gurim Store ou por aqui:

```bash
sudo apt install gurim-files
```

## Dois modos

- **Tradicional:** ícones, compacto ou detalhes, com painel de informações.
- **Colunas:** cada pasta abre ao lado da anterior, com a prévia do arquivo no fim.

Os dois têm abas, tela dividida, visão rápida (barra de espaço), etiquetas, busca, desfazer e as ações do Gurim no menu de contexto. A aparência segue as mesmas opções dos outros apps do Gurim: tema do sistema, cor de destaque, barra de título e fundo sólido, translúcido ou vidro.

![Modo Colunas](capturas/2-colunas.png)

![Opções de aparência](capturas/3-aparencia.png)

![Janela de abrir e salvar, chamada pelo navegador](capturas/4-abrir-e-salvar.png)

## O que mais ele faz

- **Janela de abrir e salvar:** quando ele é o gerenciador padrão, os outros programas usam a janela dele para anexar, enviar e salvar arquivos. Vale depois de entrar de novo na sessão. Programas que trazem uma janela própria continuam com a deles.
- **Meu computador e rede:** discos, pendrives, aparelhos encontrados na rede e conexão com servidores SFTP, Windows, NAS, WebDAV e FTP.
- **Discos:** desconectar, verificar, corrigir, otimizar, procurar blocos ruins e formatar. O disco do sistema nunca é formatado.
- **Mini player** de áudio e vídeo na própria janela.
- **Verificação** de vírus (com o ClamAV, se instalado), de arquivos com defeito e de programas disfarçados de documento.
- **Ordenação** por nome, datas, tipo, extensão, tamanho, etiqueta, dono ou permissões: uma só para todas as pastas ou uma para cada pasta.
- **Cópias à vista:** fechar a janela da cópia não cancela nada; o andamento continua na lateral.
- **Papel de parede** pelo botão direito de uma foto: área de trabalho, tela de bloqueio e tela de login (esta pede a senha).
- **Menu de contexto** que você personaliza, com compartilhar, cores, favoritos, as ações instaladas no sistema e a inteligência artificial que você já tiver no computador. Nada é enviado a uma IA sem você escolher.

## Como os arquivos são protegidos

1. A cópia é gravada com um nome temporário, na pasta de destino.
2. O disco é mandado gravar de verdade.
3. O arquivo é lido de volta e comparado com o original (BLAKE3).
4. Só então recebe o nome final.
5. Ao mover entre discos, o original só é apagado depois disso.

Um diário anota cada operação. Se a energia cair ou o programa for encerrado, ele oferece continuar de onde parou. Um arquivo que já existe nunca é trocado sem você pedir.

Miniaturas e prévias são geradas num processo isolado, sem rede e sem acesso aos seus outros arquivos. O programa se recusa a rodar como administrador.

Outras proteções:

- Senhas de servidores vão direto para o serviço que conecta; só ficam no cofre do sistema se você marcar.
- Se a identidade de um servidor SFTP mudar, a conexão é recusada.
- Um endereço que chega de outro programa só abre depois de você confirmar.
- Dois cliques nunca rodam um programa sem aviso, e um atalho `.desktop` abre como texto.
- Um pendrive não consegue usar a lixeira dele para gravar arquivos na sua pasta pessoal.
- Fotos de pendrives e de discos com senha não deixam miniaturas no computador.

### O que foi testado

Numa máquina virtual, com um disco que registra cada gravação e simula a queda em pontos diferentes:

| Discos | Quedas simuladas | Arquivos perdidos |
|---|---|---|
| ext4 e btrfs | 1017 | 0 |
| exFAT | 1034 | 0 |
| FAT32 | 2181 | 0 |

### Limites conhecidos

- **FAT32 e exFAT não têm proteção própria contra quedas.** Depois de uma queda, o arquivo que estava sendo gravado pode aparecer vazio até você escolher **Continuar**, e o reparo do disco pode deixar um arquivo extra com nome estranho (`ARQUIV~6.DAT`, `FILE0000.CHK`). Se o próprio FAT32 ficar danificado a ponto de não aceitar gravação, é preciso reparar o disco e depois escolher **Continuar**; em casos raros o reparo não resolve e o pendrive tem de ser formatado. Nos testes, nenhum original se perdeu.
- Nenhum programa protege contra defeito físico do disco. Tenha outra cópia do que importa.

## Ainda não tem

Copiar para dentro do celular, comparar arquivos e filtro por etiqueta na lateral.

## Gerar o pacote

No Ubuntu 26.04, só com pacotes assinados da distribuição, sem baixar nada do crates.io:

```bash
sudo apt install cargo dpkg-dev librust-gtk4-dev librust-gdk4-wayland-dev librust-wayland-client-dev librust-wayland-protocols-plasma-dev librust-rustix-dev librust-blake3-dev librust-serde-dev librust-serde-json-dev
```

```bash
bash empacotar.sh
```

O mesmo código gera sempre o mesmo arquivo, byte a byte.

## Testar

```bash
cargo test
```

`testes/queda.py` simula quedas de processo e de energia. Ele monta discos e precisa de root: use só numa máquina virtual descartável.

## Licença

[GPL-3.0](LICENSE) ou posterior. O [Colunas](https://github.com/fabriciopolito/colunas) é Copyright © 2026 Fabricio Polito, licença MIT; o aviso completo está em `empacotamento/copyright`. Os ícones de `dados/icones` vêm do Breeze, do KDE, sob LGPL-3.0 ou posterior.

Feito por Ériton Nascimento e equipe do [Gurim OS](https://gurimos.cloud).
