# Hysperwal 1.2

## Instalar (jeito facil)
1. No GitHub do projeto, aba **Actions > Build Hysperwal > Run workflow** (ou crie uma tag `v1.2.0`).
2. Baixe `Hysperwal-Setup.exe` (instalador com o app dentro) ou `hysperwal.exe` (app solto).

## Compilar no seu PC
De dois cliques em `build.bat` (precisa do Rust). Saida em `dist\`: `hysperwal.exe` e `Hysperwal-Setup.exe`.
As conexoes HTTPS usam Rustls com raizes WebPKI e validacao de certificados habilitada.

## Novidades da 1.2
- Renomeado para Hysperwal, logo novo e simples. Suas configuracoes antigas sao copiadas sozinhas.
- Borda da janela: sem recorte serrilhado; cantos nativos do Windows (suaves no Win11, retos no Win10).
- Mais leve: fundo do app a ~24 fps em meia resolucao, UI pausa na bandeja.
- Biblioteca Wallhaven (API oficial): busca, rolagem infinita, filtros de resolucao (HD a 8K),
  proporcao (16:9, 16:10, 21:9, 32:9), categorias, ordenacao, cache de 10 min, limite de 45 req/min.
  Chave opcional, guardada cifrada com DPAPI do Windows.
- Favoritos, historico de baixados, "definir como papel de parede do Windows" (imagens).
- Biblioteca HySper Wal: pesquisa wallpapers aprovados no Supabase, baixa a imagem original e permite aplica-la como papel de parede estatico do Windows.
- Steam: importa do seu PC o que voce ja assinou no Workshop (nao baixa nem redistribui nada).
- Comunidade: PCs na mesma rede/VPN com compartilhamento ligado.

## Fontes que NAO foram incluidas (de proposito)
- Pexels e Unsplash: os termos das APIs proibem apps de wallpaper.
- Moewalls: nao tem API; raspar o site fere os termos.
- ArtPexels: nao encontrei API publica documentada.
- Steam online: QueryFiles exige chave Steamworks e nao ha download permitido.
