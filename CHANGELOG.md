# Histórico

## 0.1.0 beta 11 — 29/12/2026

- A barra de ferramentas se ajusta a telas estreitas para manter os controles de janela acessíveis.
- Os botões da janela têm cantos arredondados e o Files usa o terminal escolhido no Gurim Desktop.

## 0.1.0 beta 9 — 29/12/2026

- Verificar, corrigir, formatar, otimizar e testar um disco, e verificar vírus e defeitos, não prendem mais as outras janelas. Fechar a janela não interrompe o trabalho: o andamento fica no pé da lateral, com botão para reabrir e, quando dá, para parar. No fim chega um aviso.
- Enquanto um disco está sendo verificado, o programa não deixa começar outro trabalho nele.

## 0.1.0 beta 8 — 28/12/2026

- O programa não fecha mais sozinho. O GTK soltava duas vezes a memória do ícone de uma janela já fechada, e a queda vinha no clique seguinte, quase sempre no do botão direito.
- “Abrir como administrador”, no botão direito de uma pasta ou do espaço vazio: abre numa aba nova, com a senha do sistema e uma faixa de aviso. Dá para criar, copiar, mover, trocar o nome e apagar. O programa e os aplicativos abertos por ele continuam sem o poder de administrador, e as pastas de que o sistema precisa para ligar não saem do lugar.
- “Mostrar na pasta” dos navegadores e de outros programas abre o Gurim Files quando ele é o gerenciador padrão. Com outro padrão, abre o outro.
- O fundo escolhido para a tela de login continua depois de trocar a versão do sistema.
- Apagar uma pasta cheia num servidor funciona.

## 0.1.0 beta 7 — 28/12/2026

- Menu do botão direito mais curto: converter, editar, borda, cor, etiqueta, favoritos, terminal, atalho e copiar caminho ficam no submenu “Ações”.
- “Propriedades” é sempre a última opção do menu.

## 0.1.0 beta 6 — 27/12/2026

- Papel de parede pelo botão direito de uma foto: área de trabalho, tela de bloqueio, tela de login ou nas três de uma vez.
- A tela de login vale para todas as contas do computador e por isso pede a senha. O mesmo menu devolve o fundo original.
- Uma foto de pendrive, de outro disco ou da rede é copiada antes para a pasta pessoal: o fundo não some quando ele for retirado.
- Para a tela de login vai uma versão nova da foto, sem os dados da câmera (lugar, data e aparelho).
- Botão “Esvaziar a lixeira” no rodapé da Lixeira. Antes só existia no botão direito.
- O item “Papel de parede” pode ser desligado em Configurações → Menu de contexto.

## 0.1.0 beta 5 — 27/12/2026

- Janela de abrir e salvar: quando o Gurim Files é o gerenciador padrão, os outros programas usam a janela dele para anexar, enviar e salvar. Vale depois de entrar de novo na sessão. Se ela falhar, ou se o padrão for outro, abre a do Plasma. Dá para desligar em Configurações.
- O menu do botão direito não trava mais quando o disco está ocupado. Antes, a janela esperava a gravação das preferências terminar.
- Passar o mouse por um item com submenu não faz mais o próximo clique se perder: antes, a opção clicada não respondia e o menu continuava aberto.
- Todos os discos aparecem: os registrados no `/etc/fstab` fora de `/media`, os sem formato, as pastas de rede ligadas pelo sistema e também quando o serviço de volumes do GNOME para.
- Disco com Windows hibernado abre só para leitura, com aviso, e “Corrigir erros” não toca nele: o reparo do sistema recusava esses discos, mas já depois de gravar neles.
- Um disco registrado para ligar com o computador não pode ser formatado, e nada mexe num disco enquanto há arquivos sendo gravados.
- Avisos sempre abrem sobre a janela do programa.
- Renomear, criar, colorir, etiquetar e criar atalhos também não seguram mais a janela.
- Clicar num espaço vazio desfaz a seleção, também no espaço entre os ícones.
- As miniaturas guardadas na memória têm um limite em bytes.

## 0.1.0 beta 4 — 27/12/2026

- O menu do botão direito abre inteiro na tela: perto da borda, sobe até caber, sem barra de rolagem.
- Personalizar o menu: nas Configurações e no próprio menu, cada item pode ser ligado ou desligado.
- Com o menu aberto, minimizar, maximizar e fechar funcionam no primeiro clique.
- Fechar a janela de cópia não cancela nada: o andamento continua no pé da lateral, com pausa. O botão de cancelar agora tem o nome escrito.
- Fechar a pergunta de arquivo repetido pula só aquele arquivo, em vez de cancelar a cópia inteira.
- Ordenação guardada por pasta ou uma só para todas. Por nome, última modificação, criação, último acesso, tipo, extensão, tamanho, etiqueta, dono e permissões, com pastas primeiro e ocultos por último.
- Tamanho da janela e pastas abertas são guardados na hora, mesmo se o computador for desligado com o programa aberto.
- Um valor desconhecido no arquivo de preferências não apaga mais as outras escolhas.
- Ícone dos AppImage que guardam a figura dentro das pastas do programa.

## 0.1.0 beta 3 — 27/12/2026

- Arrastar e soltar refeito, com uma linha mostrando onde a pasta entra nos favoritos.
- Painéis com largura ajustável; o painel de informações pode ser escondido.
- Meu computador, dispositivos na rede e conexão com servidores (SFTP, Windows, NAS, WebDAV e FTP).
- Menu dos discos: desconectar, verificar, corrigir, otimizar, testar e formatar. O disco do sistema nunca é formatado.
- Mini player de áudio e vídeo.
- Balão com as propriedades, prévia do conteúdo das pastas, ícone de AppImage e de programas do Windows.
- Cores nas pastas e favoritos.
- Compartilhar, ações instaladas no sistema e inteligência artificial no menu de contexto.
- Verificação de vírus (com o ClamAV), de arquivos com defeito e de programas disfarçados.
- Mais configurações, entre elas onde o programa abre.
- Miniaturas mais rápidas.
- Segurança: isolamento mais fechado e recusa de lixeiras, ações e endereços feitos para enganar.
- Crédito ao Colunas, de Fabricio Polito.

## 0.1.0 beta 2 — 26/12/2026

Aparência com as mesmas opções dos outros apps do Gurim: tema do sistema, fundo translúcido, cor de destaque do sistema e barra de título do KWin.

## 0.1.0 beta 1 — 26/12/2026

Primeira versão de testes: modos Tradicional e Colunas, cópia conferida no disco, continuação depois de uma queda, abas, tela dividida, visão rápida, etiquetas e ações do Gurim no menu de contexto.
