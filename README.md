# Asmonux.Assis — Assistente Desktop Cross-Platform 100% Offline

Widget leve construído em **Rust + Tauri v2 + React/TypeScript** para **Windows, macOS e Linux**, focado em baixa latência (`<= 5s`), baixo consumo de memória e execução local de **LLM (<= 2 GB)**, **STT (NVIDIA Parakeet TDT 0.6B v3 via `sherpa-onnx`)** e **TTS (`piper` + fallback offline do SO)**.

## Principais Capacidades
- **Chave Liga/Desliga da LLM Local (`Auto` | `Ligada` | `Desligada`):**
  - Em modo `Auto` (padrão), a LLM permanece desligada (`0 MB` de RAM) quando ociosa, liga rapidamente sob demanda (`llama-server` com `--mmap`) e hiberna automaticamente após inatividade.
  - Orçamento rígido de modelo: `<= 2 GiB` (padrão `Qwen2.5-1.5B-Instruct-Q4_K_M.gguf`, ~1.1 GB).
- **Ações Rápidas em `< 5s` (`FastIntentRouter`):**
  - Telemetria de sistema (RAM/CPU/processos via `sysinfo`), abertura de apps/arquivos, janelas abertas e consulta de memória sem esperar boot da LLM.
- **Conectores Multi-SO:**
  - **Office:** Leitura e geração nativa de `.xlsx`, `.docx` e `.pptx` (OOXML) + abertura nos aplicativos instalados.
  - **Terminal:** `zsh`/`bash`, `cmd`, `powershell`/`pwsh` com classificação de risco e confirmação humana (HITL) antes de comandos mutáveis.
  - **Janelas & Apps:** Lista e foca aplicativos abertos por SO.
  - **BrowserBridge (Chrome, Edge, Firefox, Safari):** Extensões em `extensions/` conectando abas abertas autenticadas ao servidor local autenticado `127.0.0.1:47891`.
- **Pesquisa Web Segura (Política B) & Mermaid:**
  - Pergunta ao usuário qual/quais buscadores usar (DuckDuckGo, Google, Bing, Brave, Startpage) e abre no navegador padrão com SafeSearch.
  - Denylist offline (pornografia, gore, hacking malicioso, dark web `.onion`/`.i2p`), Anti-SSRF e sanitização Anti-Prompt-Injection.
  - Coleta página (ex.: Top 10) → gera diagrama Mermaid validado → exporta localmente em `.mmd`, `.md` ou `.svg`.
- **Logs `.txt` Paralelos e Separados + Memória:**
  - `logs/interactions.txt`: histórico completo usado como memória BM25 pela LLM + arquivos abertos, alterados e consumidos.
  - `logs/errors.txt`: gravado paralelamente em worker separado apenas com erros e ações mal realizadas.
- **Avatares Reativos & Skins Trocáveis:**
  - 4 avatares vetoriais (`SmartBot`, `Kitsune`, `CyberCat`, `AstroBuddy`) + skins de imagem (ex.: `Zéfiro`, modelada no Blender) com reações: `smile`, `cry`, `angry`, `nauseous`, `flu`, `migraine` e estados `idle`, `listening`, `thinking`, `speaking`.

- **Só o Avatar na Tela:** o widget abre como o avatar flutuando sozinho (192 px, janela transparente e sem moldura) no canto inferior direito. Arraste para mover.
  - **Caixa rápida:** clique no avatar para abrir uma caixa pequena com o campo de texto e, abaixo, botões de ícone (o nome aparece ao parar o mouse em cima): Memória, CPU e Aplicativos em execução. O resultado aparece ali mesmo, uma informação por linha, com um totalizador no rodapé. Novo clique no avatar ou `Esc` fecha; o ícone de expandir abre o painel completo, e o botão de recolher do painel volta ao avatar no mesmo lugar.
  - **Avatar animado:** pisca, mexe a boca enquanto fala e tem um movimento próprio por humor (flutuar, balançar, tremer, pulsar...), com um "pop" ao trocar de humor e gestos à toa quando parado. Skins de imagem podem trazer quadros extras `<humor>-blink.png` e `<humor>-talk.png`. Com "reduzir movimento" ativo no sistema, o avatar não se desloca, mas continua piscando e falando.

- **Rotinas do Dia:** em repouso, o avatar segue o horário local: toma café (07:00–09:00 e 15:30–16:00),
  almoça (12:00–13:30), janta (19:00–20:30) e bebe água nos primeiros 10 minutos de cada hora (09h–22h),
  piscando durante as rotinas. Reações (pensar, falar, chorar...) têm prioridade. Horários em
  `src/utils/dailyRoutine.ts`; skins de imagem trazem os loops `coffee`, `lunch`, `dinner` e `water`.
- **Log Diário:** cada ação do dia vai para `logs/daily/AAAA-MM-DD.txt` (um arquivo por dia, data local),
  uma linha por ação: `2026-12-08 12:01:05 - ação: Abrir aplicativo/arquivo - prompt: abra a calculadora -
  resultado: Abrindo Calculadora.` Inclui os botões da caixa rápida e aparece na aba **Logs**.
- **Abrir Aplicativos Instalados:** peça na caixa rápida ou no chat ("abra a calculadora", "pode abrir o Excel?",
  "abrir ajustes do sistema"). O assistente procura entre os apps instalados (macOS: Spotlight, com os nomes em
  português; Windows: atalhos do Menu Iniciar; Linux: entradas `.desktop`), aceita parte do nome ou erro de
  digitação e, se nada bater, sugere nomes parecidos.

- **Fechar Aplicativos Abertos:** "feche a calculadora", "pode fechar o Excel?", "encerre o Teams". O assistente
  procura entre os apps abertos e pede para o app sair, como no menu "Sair": se houver algo não salvo, o próprio
  app pergunta antes (nunca força o encerramento). Não fecha apps do sistema (Finder, Dock) nem o Asmonux.Assis, e
  pergunta qual quando dois apps casam igualmente. No macOS, na primeira vez, o sistema pede para permitir que o
  Asmonux.Assis controle o app (Ajustes do Sistema → Privacidade e Segurança → Automação).

## Skins do Assistente
Cada skin é uma pasta em `src/avatars/skins/<id>/` com um `skin.json` e uma imagem transparente por humor
(`idle`, `listening`, `thinking`, `speaking`, `smile`, `cry`, `angry`, `nauseous`, `flu`, `migraine`):
um **WebP animado** (`idle.webp`, loop renderizado) ou um PNG parado (`idle.png`, que pode vir com os quadros
`idle-blink.png`/`idle-talk.png`). Humores sem imagem usam `fallbackMood`. A pasta é detectada automaticamente
no build e a skin aparece na aba **Avatares**.

```json
{ "id": "zefiro", "name": "Zéfiro", "tagline": "...", "primaryColor": "#8b3fe8", "fallbackMood": "idle" }
```

A skin `Zéfiro` é um personagem 3D gerado por script no Blender (modelo em `assets/blender/zefiro.blend`):
materiais PBR, luz de três pontos e, em cada humor, um loop de 48 quadros com piscada, barra da túnica
ondulando, chapéu e varinha balançando e os efeitos do humor. Precisa do `img2webp` (`brew install webp`):
```bash
blender -b --factory-startup --python scripts/blender/build_zefiro_skin.py -- \
  --out src/avatars/skins/zefiro --blend assets/blender/zefiro.blend --size 384 --frames 48 --fps 16
```

As 5 skins **Doom** (`doom-eternal`, `doom-classic`, `doom-voxel-verde`, `doom-voxel-comando` e `doom-voxel-crimson`) ficam em `src/avatars/skins/doom-*` com os modelos 3D `.glb` em `assets/models/doom/` — em descanso patrulham **andando**, processando correm, e na hora do almoço disparam a **Super Shotgun** com clarão de tiro. Para regerá-las no Blender:
```bash
blender -b --factory-startup --python scripts/blender/build_doom_skins.py -- \
  --glbs assets/models/doom --out src/avatars/skins --size 384 --fps 16
```

Na aba **Avatares** também há a **Entrada para Novos Avatares**, que permite importar diretamente arquivos **`.glb` 3D** (renderizados em tempo real via Three.js PBR com fundo transparente e locomoção) ou imagens **`.webp`/`.png`** personalizadas.

## Setup Rápido
```bash
# 1. Instalar dependências frontend
npm install

# 2. Baixar os motores locais (llama-server e sherpa-onnx, embutidos no instalador)
npm run fetch:runtimes

# 3. Baixar modelos offline (<= 2 GB)
bash scripts/setup-models.sh    # macOS / Linux
# ou powershell -File scripts/setup-models.ps1 no Windows

# 4. Rodar em modo desenvolvimento
npm run tauri dev
```

## Configurar o clima (WeatherAPI)

O botão **Clima** da caixa rápida (ícone de termômetro) mostra temperatura, sensação térmica, umidade, vento e condição. Ele usa a [WeatherAPI](https://www.weatherapi.com/), que tem plano gratuito. Sem a chave, o botão apenas avisa que o clima não está configurado; o resto do app funciona normalmente.

**1. Criar a conta**
- Acesse https://www.weatherapi.com/signup e cadastre-se (plano gratuito).
- Confirme o e-mail, se pedido.

**2. Copiar a chave**
- Entre em https://www.weatherapi.com/my/.
- Copie o valor do campo **API Key** (uma sequência de letras e números). Não compartilhe essa chave.

**3. Definir as variáveis de ambiente**

A variável se chama `WEATHER_API_KEY` (obrigatória). A cidade não vai na variável: escolha-a na aba **Configurações** (passo 5).

- **Linux (abrindo pelo menu, sem terminal):** crie o arquivo `~/.config/environment.d/asmonux.conf` com:
  ```ini
  WEATHER_API_KEY=cole_sua_chave_aqui
  ```
  Depois saia e entre de novo na sessão (ou reinicie).
- **Linux (abrindo pelo terminal):** adicione ao `~/.bashrc` (ou `~/.zshrc`):
  ```bash
  export WEATHER_API_KEY="cole_sua_chave_aqui"
  ```
  Depois rode `source ~/.bashrc` ou abra um terminal novo.
- **macOS:** no Terminal, rode `launchctl setenv WEATHER_API_KEY "cole_sua_chave_aqui"` e reinicie o app. Esse ajuste vale até reiniciar o Mac; para deixar permanente, adicione o `export` ao `~/.zshrc` e abra o app pelo terminal.
- **Windows:** no PowerShell, rode `setx WEATHER_API_KEY "cole_sua_chave_aqui"`. Feche e abra o app de novo; `setx` só vale para programas abertos depois dele.

**4. Reiniciar o Asmonux.Assis** para ele ler a variável.

**5. Escolher a localização (aba Configurações):**
- Abra a aba **Config** e vá até o cartão **Clima**.
- Deixe o interruptor **Usar cidade cadastrada** desligado para usar a localização pelo IP da conexão (padrão).
- Para usar uma cidade: digite o nome (ex.: `Campinas`), clique em **Salvar** e ligue o interruptor. Sem cidade digitada, o app não liga o modo e avisa.
- A mudança vale na hora e descarta o cache do clima.

**6. Testar:** clique no avatar, depois no ícone de termômetro. Se aparecer "Clima · <cidade>" com a temperatura, está pronto. Se aparecer uma mensagem de erro:
- "defina a variável de ambiente WEATHER_API_KEY": a variável não chegou ao app. Confira o nome (maiúsculas) e reinicie pela forma descrita no seu sistema.
- "Chave da WeatherAPI inválida": copie a chave de novo do painel e troque o valor.
- "Cidade não encontrada": ajuste o nome da cidade na aba Configurações (nome simples, ex.: `Campinas`), ou desligue o interruptor para usar o IP.

Os dados ficam em cache por 10 minutos para não gastar a cota gratuita a cada clique. A chave nunca vai para o `config.json` nem para o repositório.

## Instalador (distribuição)
```bash
npm run dist
```
Gera em `src-tauri/target/release/bundle/`:
- `dmg/Asmonux.Assis_<versão>_aarch64.dmg` — instalador para macOS (arraste o Asmonux.Assis para Aplicativos);
- `macos/Asmonux.Assis.app` — o app.

O instalador já traz os motores, baixados e conferidos por SHA-256 em `scripts/fetch-llama.mjs` e
`scripts/fetch-sherpa.mjs`: o `llama-server` (llama.cpp, MIT) para a conversa e o `sherpa-onnx-offline`
(sherpa-onnx, Apache-2.0, com ONNX Runtime, MIT) para a voz. Os **modelos** não vão no instalador: são
baixados juntos na primeira abertura (~1,7 GB), com uma barra de progresso na caixa do assistente e um
selo "IA 34%" no avatar:
- **Conversa:** Qwen2.5-1.5B-Instruct (~1,0 GB, Apache-2.0);
- **Voz (STT):** NVIDIA Parakeet TDT 0.6B v3 em ONNX int8 (~640 MB, CC-BY-4.0), que entende português e
  mais 24 línguas e detecta a língua sozinho.

O download retoma de onde parou se a conexão cair, confere o SHA-256 de cada arquivo (fixado por commit no
Hugging Face) e checa o espaço em disco antes de começar. Sem internet, todo o resto funciona; conversa
livre e voz ficam disponíveis quando o download terminar. Atribuições e licenças:
[`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md), que também vai dentro do app.

Cada sistema gera o próprio instalador na própria máquina: rode `npm run dist` no Windows (gera `.msi` e
`.exe`) ou no Linux (`.deb`, `.rpm`, `.AppImage`); o script baixa o `llama-server` da plataforma certa.

**Assinatura (macOS):** sem um certificado Apple Developer ID o app sai com assinatura local (*ad-hoc*), e o
macOS bloqueia a primeira abertura de um app baixado da internet. Para abrir: Ajustes do Sistema →
Privacidade e Segurança → "Abrir Mesmo Assim". Para distribuir sem esse aviso, configure
`bundle.macOS.signingIdentity` com o Developer ID e faça a notarização (`APPLE_ID`, `APPLE_PASSWORD`,
`APPLE_TEAM_ID` no `tauri build`).

Para testar a primeira abertura sem mexer nos seus dados, use outra pasta de dados:
```bash
ASMONUX_ASSIS_HOME=/tmp/asmonux-assis-teste src-tauri/target/release/bundle/macos/Asmonux.Assis.app/Contents/MacOS/asmonux-assis
```

## Instalação das Extensões de Navegador
1. Abra `logs` no widget (ou `~/.asmonux.assis/config.json`) e copie `browser_bridge_token`.
2. Carregue a pasta correspondente ao navegador:
   - **Chrome / Edge:** `extensions/chrome-edge/` em modo desenvolvedor (*Carregar sem compactação*).
   - **Firefox:** `extensions/firefox/manifest.json` em `about:debugging#/runtime/this-firefox`.
   - **Safari (macOS):** siga `extensions/safari/README.md` com `xcrun safari-web-extension-converter`.

## Verificação
```bash
npx tsc --noEmit && npm test && npm run build
cd src-tauri && cargo test
```
