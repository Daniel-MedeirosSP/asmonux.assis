# Arquitetura & Diagramas

O Asmonux.Assis segue o **Caminho A (Rust + Tauri v2 + React 19 / TypeScript)** para combinar latência determinística no backend nativo com renderização leve de diagramas **Mermaid** e avatares SVG na interface WebView do sistema operacional.

## Topologia Modular

```mermaid
flowchart TB
    subgraph UI["Widget UI (React 19 + TypeScript + Tauri WebView)"]
        AV["AvatarStage (SmartBot, Kitsune, CyberCat, AstroBuddy)"]
        SW["LlmPowerSwitch (Auto | Ligada | Desligada)"]
        CH["Chat Texto & Voz Offline (WAV 16kHz + TTS)"]
        MM["MermaidPanel + Export (.mmd / .md / .svg / .png)"]
    end

    subgraph CORE["Core Engine — Rust (src-tauri/src)"]
        RT["FastIntentRouter (< 20ms)"]
        LLM["LlmLifecycleManager (llama-server <= 2 GiB)"]
        SG["WebGuard Política B (Denylist / SafeSearch / Anti-SSRF)"]
        MEM["TxtMemoryStore (BM25 sobre interactions.txt)"]
        subgraph LOGS["DualAsyncLogger (Canais MPSC Paralelos)"]
            LI["Worker 1 -> logs/interactions.txt"]
            LE["Worker 2 -> logs/errors.txt"]
        end
    end

    subgraph OS["Conectores Multi-SO"]
        APP["AppLauncher & sysinfo"]
        OFF["Office OOXML (xlsx / docx / pptx)"]
        TRM["Terminal (zsh / bash / cmd / pwsh + HITL)"]
        WIN["Window Automation (macOS / Windows / Linux)"]
        BRG["BrowserBridge (127.0.0.1:47891 + X-Asmonux-Assis-Token)"]
    end

    UI <--> CORE
    RT --> APP & OFF & TRM & WIN & SG & LLM
    LLM <--> MEM
    SG --> BRG
    CORE -. eventos .-> LI
    CORE -. falhas .-> LE
    LI -. indexação .-> MEM
```

## Ciclo de Vida da LLM (`Auto` / `On` / `Off`)

```mermaid
stateDiagram-v2
    [*] --> Sleeping: PowerMode = Auto (0 MB RAM)
    [*] --> Off: PowerMode = Off (0 MB RAM)
    Sleeping --> Starting: Consulta conversacional / Mermaid
    Starting --> Ready: llama-server /health OK (<= 2 GiB GGUF)
    Ready --> Generating: Inference local (/v1/chat/completions)
    Generating --> Ready: Resposta concluída
    Ready --> Sleeping: Idle timeout (padrão 15s em Auto)
    Ready --> Off: Usuário desliga chave (kill imediato)
    Off --> Starting: Usuário alterna para On ou Auto + consulta
```

## Pipeline de Logging Paralelo & Memória `.txt`

```mermaid
flowchart LR
    ACT["Ação do Assistente"] -->|"mpsc #1"| W1["Worker Interações"]
    ERR["Erro / Bloqueio"] -->|"mpsc #2"| W2["Worker Erros"]
    W1 --> I["logs/interactions.txt\n(opened / modified / consumed)"]
    W2 --> E["logs/errors.txt\n(failed_action / error_code)"]
    I --> BM25["TxtMemoryStore (BM25 < 50ms)"]
    BM25 --> PROMPT["Contexto compacto para LLM"]
```
