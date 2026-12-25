# SPEC — Asmonux.Assis (Cross-Platform Offline Desktop AI Widget)

## 1. Why (Por que existe)
Usuários precisam de um assistente desktop leve, sempre acessível em modo widget, capaz de agir em menos de 5 segundos sobre aplicativos locais (Word, Excel, PowerPoint, Terminal, janelas abertas e navegador), realizar pesquisas seguras na internet, sintetizar dados de páginas web em diagramas Mermaid exportáveis e conversar por texto e voz **100% offline** com LLM local de até **2 GB** controlada por chave **Liga/Desliga (On-Demand)**.

## 2. Capabilities (Capacidades)
- **Execução Multiplataforma:** Windows, macOS e Linux (Rust + Tauri v2 + React/TypeScript).
- **Abertura e Interação com Aplicativos:**
  - Abertura rápida de aplicativos e arquivos locais (`AppLauncher`) + telemetria de sistema (`sysinfo`).
  - Leitura, escrita e automação Office (`.xlsx`, `.docx`, `.pptx` via OOXML nativo + adapters COM/AppleScript/LibreOffice).
  - Execução controlada em terminais (`zsh`/`bash`, `cmd`, `powershell`/`pwsh`) com classificação de risco e confirmação humana (HITL).
  - Automação/inspeção de janelas abertas por SO (`UIA` Windows, `AXUIElement`/AppleScript macOS, `AT-SPI2`/X11 Linux).
  - Ponte autenticada local (`BrowserBridge`) com extensões para **Chrome, Edge, Firefox e Safari** para ler abas abertas/autenticadas.
- **Pesquisa Web Segura & Coleta → Mermaid:**
  - Ao pedir pesquisa na internet, questiona o usuário sobre qual/quais buscadores usar (DuckDuckGo, Google, Bing, Brave, Startpage) e abre no navegador padrão com SafeSearch forçado.
  - Política B de segurança: Denylist offline (pornografia, gore, hacking malicioso, dark web `.onion`/`.i2p`), bloqueio Anti-SSRF (IPs internos/loopback/metadata) e sanitização Anti-Prompt-Injection.
  - Coleta de página (ex.: Top 10) → processamento pela LLM local → geração e validação de diagrama Mermaid + exportação local (`.mmd`, `.svg`, `.png`, `.md`).
- **LLM Local ≤ 2 GB com Chave Liga/Desliga:**
  - Modelo padrão `Qwen2.5-1.5B-Instruct-Q4_K_M.gguf` (≤ 2 GB).
  - Modos `AUTO` (desligada `0 MB` em idle, liga sob demanda e desliga após timeout), `ON` e `OFF`.
- **Voz 100% Offline:** STT local (NVIDIA Parakeet TDT 0.6B v3 via `sherpa-onnx`) + TTS local (`piper` ONNX + fallback offline nativo do SO).
- **Logs `.txt` Paralelos e Separados + Memória:**
  - `logs/interactions.txt` (memória BM25 da LLM + arquivos abertos, alterados e consumidos).
  - `logs/errors.txt` (erros da aplicação e ação mal realizada), gravados por workers assíncronos independentes.
- **Catálogo de Avatares Reativos:**
  - Lista selecionável de avatares (`SmartBot`, `Kitsune`, `CyberCat`, `AstroBuddy`) com reações: `smile`, `cry`, `angry`, `nauseous`, `flu`, `migraine`, além de `idle`, `listening`, `thinking`, `speaking`.

## 3. Constraints (Restrições)
- **SLA:** Toda interação deve iniciar ação ou responder em **≤ 5 segundos** (`FastIntentRouter` < 200ms para ações determinísticas; `llama-server` com `--mmap` para respostas LLM).
- **Orçamento de LLM:** Arquivo GGUF estritamente `≤ 2 GB` e `0 MB` de RAM quando desligada (`OFF` ou `AUTO` em sleep).
- **Offline-first:** LLM, STT e TTS operam 100% localmente sem dependência de APIs em nuvem; acesso externo apenas quando o usuário solicita pesquisa/coleta web segura.
- **Segurança:** Zero execução destrutiva automática no terminal; bloqueio rigoroso de conteúdo impróprio e SSRF; token obrigatório no `BrowserBridge`.

## 4. Non-Goals (Fora de Escopo)
- Treinamento ou fine-tuning de modelos dentro do widget.
- Sincronização em nuvem de logs ou telemetria externa.
- Bypass de permissões de Acessibilidade/SO ou controle remoto sem consentimento do usuário.

## 5. Success Signal (Critério de Sucesso)
- `cargo test`, `npm test`, `tsc --noEmit`, `npm run build` e build Tauri passam 100%.
- Testes determinísticos comprovam separação paralela de `interactions.txt` e `errors.txt`, rastreamento de arquivos, bloqueios da Política B, chave `AUTO/ON/OFF` ≤ 2 GB, geração/exportação Mermaid, reações de avatar e latência `≤ 5s` no `FastIntentRouter`.
