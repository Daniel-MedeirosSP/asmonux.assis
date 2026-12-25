# Asmonux.Assis — Assistente Desktop Cross-Platform Offline

!!! info "Docs-as-Code & TechDocs"
    Esta documentação é versionada junto ao código-fonte e validada continuamente via `mkdocs build --strict` e `catalog-info.yaml` (`backstage.io/techdocs-ref: dir:.`).

O **Asmonux.Assis** é um widget desktop residente para **Windows, macOS e Linux**, desenvolvido em **Rust + Tauri v2 + React/TypeScript**, projetado para agir em **menos de 5 segundos** com **LLM local ≤ 2 GiB**, **voz 100% offline (STT + TTS)**, conectores nativos de produtividade e proteção web **Política B**.

## Pilares do Projeto

| Pilar | Implementação | Benefício Principal |
|---|---|---|
| **Performance & Footprint** | Core Rust (`zero GC`) + WebView nativo Tauri v2 | ~35–70 MB em repouso e SLA `<= 5s` |
| **LLM On-Demand (≤ 2 GiB)** | `LlmLifecycleManager` (`Auto` / `On` / `Off`) | `0 MB` em idle; liga rápido sob demanda via `llama-server` |
| **Voz 100% Offline** | NVIDIA Parakeet TDT 0.6B v3 via `sherpa-onnx` (STT) + `piper` ONNX / síntese nativa do SO (TTS) | Zero envio de áudio para nuvem |
| **Memória & Auditoria Paralela** | Workers independentes em `interactions.txt` e `errors.txt` + BM25 | Rastreio de arquivos abertos/alterados/consumidos sem locks |
| **Conectores Multi-SO** | Apps, Office OOXML, Terminal (HITL), Janelas e `BrowserBridge` | Integração Chrome, Edge, Firefox, Safari e suíte Office |
| **Segurança (Política B)** | Denylist offline + SafeSearch + Anti-SSRF + Anti-Prompt-Injection | Bloqueia conteúdo impróprio e comandos destrutivos |

## Navegação Rápida

- [Especificação (SPEC)](SPEC.md) — capacidades, restrições e critérios de aceite.
- [Arquitetura & Diagramas](architecture.md) — topologia, fluxos da chave da LLM e logging paralelo.
- [Conectores, Extensões & Avatares](features-and-connectors.md) — Office, Terminal, BrowserBridge e catálogo de avatares.
- [Segurança (Política B) & Privacidade](security-and-governance.md) — camadas de defesa e tokens locais.
- [Operação, Modelos Offline & SLA](operations.md) — setup de modelos, testes e bundles nativos.
