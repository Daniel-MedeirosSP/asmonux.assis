# ADR-004: Política Web Segura (Opção B) & BrowserBridge Multi-Navegador

## Status
Aprovado.

## Contexto
O widget deve realizar pesquisas no navegador padrão (questionando o usuário sobre qual/quais buscadores utilizar), coletar páginas abertas ou URLs para gerar diagramas Mermaid via LLM, e permitir que a LLM pesquise na internet bloqueando sites impróprios (pornografia, hacking malicioso, dark web, gore e similares). O usuário selecionou a **Política B** e suporte a **Chrome, Edge, Firefox e Safari**.

## Decisão
1. **Defesa em 4 Camadas (`WebGuard`):**
   - **Denylist Offline + Classificador Léxico:** Bloqueia domínios, TLDs (`.onion`, `.i2p`, `.loki`, `.bit`) e termos ligados a pornografia/NSFW, gore/violência extrema, hacking malicioso/warez/exploit markets e phishing/malware.
   - **Proteção Anti-SSRF:** Aceita apenas `http`/`https`, bloqueia `localhost`, `.local`, `.internal` e qualquer IP privado/loopback/link-local/multicast (`127.0.0.0/8`, `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `169.254.0.0/16`, `::1`, `fc00::/7`, `fe80::/10`).
   - **SafeSearch Forçado:** Injeta parâmetros estritos de SafeSearch nas URLs de DuckDuckGo (`kp=1`), Google (`safe=active`), Bing (`adlt=strict`), Brave (`safesearch=strict`) e Startpage (`prf=`).
   - **Anti-Prompt-Injection:** Remove `<script>`, `<style>`, comentários HTML e caracteres invisíveis; envolve conteúdo extraído em delimitadores `[UNTRUSTED_WEB_DATA]` sem permissão automática de escrita/shell.
2. **BrowserBridge Local Autenticado (`127.0.0.1:47891`):**
   - Servidor HTTP local exigindo header `X-Asmonux-Assis-Token` (token gerado em `~/.asmonux.assis/config.json`).
   - Extensões dedicadas em `extensions/chrome-edge/`, `extensions/firefox/` e `extensions/safari/` compartilhando extrator DOM (`extensions/shared/`) para capturar aba ativa autenticada, listas Top 10 e tabelas.

## Consequências
- Pesquisa e coleta web com bloqueio determinístico offline mesmo antes de qualquer conexão TCP.
- Leitura fiel de abas autenticadas nos 4 navegadores solicitados sem violar sandboxes.
