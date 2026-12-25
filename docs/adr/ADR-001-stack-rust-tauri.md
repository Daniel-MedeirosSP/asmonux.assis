# ADR-001: Stack Rust + Tauri v2 + React/TypeScript (Caminho A)

## Status
Aprovado pelo usuário em 2026-12-07.

## Contexto
O Asmonux.Assis precisa rodar em Windows, macOS e Linux como widget residente com footprint mínimo, latência inicial `< 5s`, acesso nativo a processos, sistema de arquivos, janelas e áudio offline, além de renderizar diagramas Mermaid, gráficos e avatares animados a 60fps.

## Decisão
Adotar **Rust + Tauri v2** para o Core Engine e **React 19 + TypeScript + Vite** na camada de apresentação WebView nativa (`WebView2` / `WKWebView` / `WebKitGTK`).

## Alternativas Descartadas
- **Rust Puro (`iced` / `egui` / `Slint`):** Não possui renderizador Mermaid maduro nativo; exigiria 3× mais código para gráficos, texto rico e avatares vetoriais animados.
- **Electron (Node.js + Python):** Consumo de RAM em idle de 220–450 MB e cold start de 1.5–3.5s, comprometendo o SLA e a leveza do widget.
- **Python puro / Go / C++ Qt:** Empacotamento multiplataforma frágil ou alto risco de segurança de memória e licenciamento.

## Consequências
- Consumo em idle de ~35–70 MB sem LLM carregada.
- Zero GC pause no roteamento de intenções, logging paralelo e guarda de segurança.
- Compilação nativa por alvo via GitHub Actions para `.msi`/`.exe`, `.dmg`/`.app` e `.AppImage`/`.deb`.
