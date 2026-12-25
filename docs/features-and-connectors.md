# Conectores, Extensões & Avatares

## 1. FastIntentRouter (SLA ≤ 5s)

Antes de acionar a LLM local, o roteador em `src-tauri/src/router/intent_router.rs` classifica intenções determinísticas em **< 20 ms**:

- **Telemetria de Sistema:** consulta RAM, CPU e top processos via `sysinfo` sem acordar a LLM.
- **Abertura de Aplicativos e Arquivos:** mapeia nomes amigáveis e caminhos para `open` (macOS), `cmd /C start` (Windows) ou `xdg-open` (Linux).
- **Pesquisa Web Segura:** dispara o modal perguntando **qual ou quais mecanismos de busca** utilizar (DuckDuckGo, Google, Bing, Brave Search, Startpage) antes de abrir o navegador padrão.
- **Memória de Arquivos:** responde quais arquivos foram abertos, alterados ou consumidos consultando `logs/interactions.txt`.
- **Coleta → Mermaid:** extrai dados estruturados (ex.: Top 10) de URL ou da aba ativa do navegador, gera diagrama Mermaid validado e habilita exportação local (`.mmd`, `.md`, `.svg`, `.png`).

## 2. Conectores Multi-SO (`src-tauri/src/connectors/`)

| Conector | Arquivo | Responsabilidade |
|---|---|---|
| **Apps & Telemetria** | `apps.rs` | Abertura cross-platform de apps/URLs + snapshot CPU/RAM |
| **Office OOXML** | `office.rs` | Leitura `.xlsx`, `.docx`, `.pptx` (`calamine`, `zip`, `quick-xml`) e escrita `.xlsx`/`.docx` |
| **Terminal Controlado** | `terminal.rs` | Execução em `zsh`/`bash`/`cmd`/`pwsh` com gate HITL para comandos mutáveis |
| **Automação de Janelas** | `window_automation.rs` | Listagem e foco de janelas (`osascript` macOS, PowerShell Win32, `wmctrl` Linux) |
| **Coletor Web** | `web_collector.rs` | Fetch HTTP seguro validado pelo `WebGuard` + sanitização HTML |
| **BrowserBridge** | `browser_bridge.rs` | Servidor local `127.0.0.1:47891` autenticado por `X-Asmonux-Assis-Token` |

## 3. Extensões dos 4 Navegadores (`extensions/`)

Todas as extensões compartilham o extrator DOM (`extensions/shared/collector.js`) capaz de capturar HTML limpo e listas ranqueadas (Top 10 / tabelas):

- **Google Chrome & Microsoft Edge:** `extensions/chrome-edge/manifest.json` (Manifest V3).
- **Mozilla Firefox:** `extensions/firefox/manifest.json` (Manifest V3 com `browser_specific_settings.gecko`).
- **Apple Safari (macOS):** `extensions/safari/manifest.json` + guia `extensions/safari/README.md` (`xcrun safari-web-extension-converter`).

## 4. Voz 100% Offline (`src-tauri/src/voice/`)

- **STT (`stt.rs`):** UI grava áudio PCM mono 16 kHz em memória (`src/utils/audioWav.ts`) e envia ao `sherpa-onnx-offline` com o modelo NVIDIA Parakeet TDT 0.6B v3 (ONNX int8, 25 línguas, detecta o idioma sozinho). O binário vem dentro do instalador; o modelo é baixado na primeira abertura. Configs antigas com `whisper-cli` são migradas sozinhas.
- **TTS (`tts.rs`):** utiliza `piper` ONNX (`pt_BR-faber-medium.onnx`) como motor primário e fallback offline nativo do SO (`say` no macOS, `System.Speech` no Windows, `espeak-ng`/`spd-say` no Linux).

## 5. Catálogo de Avatares & Reações

O catálogo em `src/avatars/catalog.ts` disponibiliza 4 avatares selecionáveis (`SmartBot`, `Kitsune`, `CyberCat`, `AstroBuddy`), acionados pelo motor `src-tauri/src/avatar/mood_engine.rs` com as 6 reações obrigatórias:

- `smile` — interações positivas e concluídas com sucesso;
- `cry` — frustração, pedido de desculpas ou sequência de falhas;
- `angry` — hostilidade ou bloqueio de conteúdo impróprio pela Política B;
- `nauseous` — termos de enjoo/passar mal ou bloqueio de conteúdo explícito/gore;
- `flu` — sintomas de gripe/febre ou saturação de CPU/RAM (`>= 92%`);
- `migraine` — relato de enxaqueca ou `>= 3` erros consecutivos.
