# Hysperwal 1.8.3

## Instalar
Aba **Actions > Build Hysperwal > Run workflow** no GitHub (ou crie uma tag `v1.8.3`) e baixe `Hysperwal-Setup.exe`
(instalador com o app dentro) ou `hysperwal.exe`. No PC: `build.bat` gera os dois em `dist\`.

## Novidades da 1.3
- Biblioteca HySper Wal (Supabase) e **colar ID** (HW-XXXXXXXX) para baixar direto. Wallhaven removido.
- **Fontes por API**: botao "+ Fonte"; o app testa (rede, JSON, links de imagem/video) e so adiciona se funcionar. Chave cifrada com DPAPI.
- Aba Steam so aparece se voce tem wallpapers do Workshop no PC. ID numerico da Steam abre a pagina na Steam (nada e baixado/redistribuido).
- Widgets (relogio, data, texto) sobre o wallpaper da area de trabalho. Nao existe widget na tela de bloqueio do Windows.
- Comunidade: atualiza sozinha, filtro, status online/offline, sem piscar.
- Galeria sem piscar ao trocar wallpaper; aviso "Aplicando...".
- Faixa inferior com elevacao central (do seu desenho); alca de redimensionar removida.
- Desempenho do app: fundo animado, animacoes e vidro liquido ligam/desligam; modo leve.
- Pastas: abrir pasta da biblioteca; botao ↗ abre o arquivo selecionado.
- Instalador: limpa restos do CapimmWallpaper, atualiza sem erro, cria desinstalador.
  Desinstalador com janela, opcao de apagar ou manter seus dados.
- Termos, Privacidade e Licenca (hysperwal.com) no app e no instalador.
- Inicio mais rapido: o motor web so e criado quando o wallpaper precisa dele.

## Novidades da 1.4
- Corrigido: janela branca ao fechar e sumir ao minimizar; erro de certificado (TLS) na biblioteca.
- Modo de proporção **Auto** (preenche se a imagem é parecida com a tela, senão mostra inteira sobre fundo desfocado).
- Filtro de proporção da biblioteca busca páginas seguintes sozinho quando uma página fica vazia.
- Widgets novos: analógico, calendário, contagem regressiva, progresso, música (Windows), imagem (link ou arquivo), texto com fonte/negrito/itálico/alinhamento, cartão de vidro e animação de entrada vinda de fora da tela.
- Sem piscar preto ao editar widgets (atualização no lugar).
- Visual: cards com borda que expande, dock liquid glass, fundo com ondas.

## 1.4.1
- Removida a faixa preta do rodapé: o conteúdo rola por baixo da dock, sem cortar as imagens.
- Dock e vidro refeitos; bordas mais claras; fundo pixelado (dither) animado.
- **Colar link**: cole um link do Pinterest (pin) ou de qualquer imagem no campo da Biblioteca.
- Formatos extras: SVG, QOI, PNM, HDR, DDS (viram PNG ao importar), além de TIFF, ICO, TGA.
- Botão ✦ nos cards de imagem: melhora a qualidade (aumenta até 4K com Lanczos e dá nitidez) e salva uma cópia HD.

## 1.5.0
- Visual do site (Figtree, vidro igual, barra de rolagem) em todo o app.
- Dock limpa: sem barra para fora e sem bolinha no hover.
- Cards sem a linha extra; só elevação e luz que segue o mouse. Entrada em cascata e troca de aba animada.
- Botão direito próprio nos cards da galeria (usar, favoritar, melhorar HD, definir no Windows, compartilhar, pasta, remover).
- Seletores próprios: o card expande para baixo com as opções.
- Widgets: itens recolhíveis, sem rolagem dentro do card, botões em grade, pré-visualização fixa.
- Tela inicial: contador, "em uso agora" e busca na galeria.

## 1.6.0
- Seletores com lista flutuante (nada se move). Widgets: 2 cards em cima + editor embaixo.
- Aparência do fundo: pixelado liga/desliga, tamanho do pixel, cor e intensidade (aba Sistema).
- Vidro mais escuro para ler melhor; cantos arredondados suaves no Windows 10 (janela transparente; opção em Sistema, reinicie para aplicar).
- Ícone novo. Instalador em assistente (Boas-vindas, Licença e Termos com aceite obrigatório, Opções, Instalação, Concluído) com janela normal do Windows.
- Licença do aplicativo em `LICENCA-APP.txt` (texto em `assets/license.txt`). Alinhe com o LICENSE do repositório.

## 1.7.0
- Novo visual: papel mate (textura de grão), superfícies chapadas e limpas, menu lateral à esquerda (como no mockup).
- Página inicial: busca e ordenação no topo, hero com o H animado (motion graphics: palavras subindo, ondas, órbitas, parallax), filtros com ícones e indicador deslizante, contador animado.
- Logos novas em `assets/brand/` (ícone preto, ícone branco, glifo). `assets/icon.ico` foi refeito a partir do ícone preto.
- Fundo do app: por padrão sem pixelado (continua configurável na aba Sistema).

## 1.7.1 — referências de design
Menus e propósito intactos. Hero com arcos de luz animados, tiles "bento" (na galeria / em uso agora / favoritos), meio-tom pontilhado no rodapé, painel lateral do instalador com granulado e passos numerados (pílula branca no passo ativo).

## 1.8.0 — novo layout (desenho do usuário)
- **Moldura preta** com painel de conteúdo arredondado. **Busca no recorte do topo** (nas outras abas o recorte mostra o nome da aba, com troca animada).
- **Menu lateral**: categorias em cima e **wallpapers favoritos embaixo**, como playlists. Clique num favorito para aplicar; o em uso ganha anel de destaque. Ao favoritar, a miniatura **voa** do card até o menu.
- **Ícones novos** no estilo do símbolo (cortes diagonais, cantos suaves, peça solta), em todo o menu e nos botões da janela.
- Animações refinadas: o bloco do menu estica até o item escolhido (sem círculos/ondas expansivas), troca de aba com desfoque, botões com mola.
- Cor de destaque lima nos botões, no item ativo e no título. Corrigido o título da página inicial, que aparecia minúsculo.
- Fundo animado agora vem desligado por padrão (menos GPU). Instalador no mesmo visual, com animação de conclusão.

## 1.8.1 — refinamento (feedback de uso)
- **Corrigido:** ao abrir pelo atalho / busca do Windows com o app na bandeja, os botões minimizar/maximizar/fechar travavam. Agora a segunda execução pede para a janela aberta se mostrar pelo mesmo caminho da bandeja.
- **Recorte do topo** agora é a própria borda: contém a busca e os **filtros de categoria** (sempre à mão, sem voltar ao topo; o filtro ativo expande com o nome), e **expande para as notificações**. Corrigida a troca de título que se sobrepunha ao trocar de aba rápido.
- **Menu lateral:** o nome do item vira a própria borda que expande e viaja até o próximo botão; escala automática com o tamanho da janela; lente alinhada em qualquer DPI.
- **Cards novos:** miniatura grande, selo e ações com ícones novos aparecendo no hover, favorito em destaque.
- **Página inicial** sem efeitos decorativos (arcos, órbitas, ondas); destaque lima chapado.
- **Desempenho:** removido o fundo animado WebGL (RAM/GPU) e o desfoque dos painéis; mídia da galeria só carrega perto da tela e é liberada ao rolar; sem rastreio de mouse nos cards.
- **Ajustes do app:** removidas as opções de fundo animado/pixelado/vidro líquido (o visual atual é o padrão).
- Janela padrão maior (1120x700, mínimo 900x600). Instalador com indicador deslizante, percentual e caixas de seleção novas.

## 1.8.2
- **Corrigido:** busca, filtros e "Mais recentes" não respondiam (o clique virava "arrastar a janela"). Duplo clique no recorte não maximiza mais.
- **Menu lateral:** tamanhos sempre inteiros e pares (nada de meio pixel, por isso ficava torto); sem tooltip duplicado (só a borda que expande mostra o nome); animação de expandir mais suave, com o texto aparecendo depois.
- **Bordas retas:** a janela deixou de ser arredondada por região do Windows (causava pontas serrilhadas/brancas). O painel interno mantém os cantos.
- **Memória:** imagens da galeria viram miniaturas pequenas (antes cada card segurava a imagem inteira, 4K incluso); só 2 carregam por vez; tudo é liberado quando o app vai para a bandeja ou é minimizado.
- **Cards:** título e ações sobre a imagem (as ações sobem no hover), selo "Ativo" com marcador, GIF anima só no hover.
- **Antivírus:** o instalador não usa mais `cmd`/`ping` para se apagar nem encerra processos de versões antigas; metadados de versão completos nos dois executáveis. Para zerar de vez os alertas é preciso assinar os .exe (certificado de assinatura de código) e enviar o arquivo em https://www.microsoft.com/wdsi/filesubmission como falso positivo.

## 1.8.3
- **Menu lateral menor** (68 px) e sem desalinhamento: o bloco claro do item ativo agora faz parte do próprio botão; só uma "sombra" desliza ao trocar de aba. O contorno do favorito em uso não cobre mais o nome.
- **Ordenar** ("Mais recentes") agora abre dentro do recorte: a borda desce junto, com as opções entrando em sequência.
- **Aparência** (aba Sistema): cor principal (paleta + qualquer cor), tom do painel (Preto/Grafite/Azulado/Quente), cantos (retos/suaves/redondos) e tamanho do menu. Tudo salvo e com botão de restaurar.
- **Widgets redesenhados** (referência iPad/Mac): cartões de vidro escuro monocromáticos, relógio analógico com números, calendário com o dia em círculo, anéis de progresso (dia/ano), contagem com número grande e novo widget **Bateria**. A pré-visualização usa o mesmo renderizador do wallpaper e mostra o seu wallpaper atual ao fundo.
