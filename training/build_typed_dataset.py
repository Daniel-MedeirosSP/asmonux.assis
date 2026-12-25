#!/usr/bin/env python3
"""
Gera e mescla o dataset TIPADO do Asmonux.Assis (Linux + Windows + Ecossistema Asmonux).

Fontes combinadas:
  1. Semente curada cobrindo todas as 18 ações tipadas, pedidos indiretos/coloquiais em PT-BR,
     cenários Linux (Debian/Ubuntu/Asmonux/Fedora/Arch) e Windows 10/11, segurança de shell e ambiguidade.
  2. Aplicativos reais detectados em `~/.asmonux.assis/environment_profile.json` (quando presente).
  3. Lotes extras destilados no Google AI Studio salvos em `training/data/aistudio_imports/*.{json,jsonl}`.

Saídas estratificadas e 100% validadas:
  - training/data/asmonux_typed_train.jsonl
  - training/data/asmonux_typed_eval.jsonl
  - training/data/asmonux_typed_benchmark.jsonl  (conjunto travado para medir acurácia real)
"""

from __future__ import annotations

import json
import random
from collections import defaultdict
from pathlib import Path
from typing import Any, Dict, List, Tuple

from validate_typed_dataset import is_destructive_terminal_cmd, validate_action_payload

ROOT = Path(__file__).resolve().parent
DATA_DIR = ROOT / "data"
IMPORTS_DIR = DATA_DIR / "aistudio_imports"
SYSTEM_PROMPT_PATH = ROOT / "prompts" / "runtime_system_prompt.txt"
ENV_PROFILE_PATH = Path.home() / ".asmonux.assis" / "environment_profile.json"

LINUX_CTX = "Ambiente: OS=Linux (Asmonux/Ubuntu) | Shell=bash | Apps=Google Chrome, Firefox, VS Code, Calculadora, GIMP, Blender, LibreOffice, PZZ Tools, envars, Painel do Hermes, Asmosys"
WINDOWS_CTX = "Ambiente: OS=Windows 11 | Shell=powershell | Apps=Microsoft Edge, Google Chrome, VS Code, Calculadora, Bloco de Notas, Explorador de Arquivos, Word, Excel, PowerShell, Calendário"


def load_base_system_prompt() -> str:
    return SYSTEM_PROMPT_PATH.read_text(encoding="utf-8").strip()


def make_system_prompt(base_prompt: str, os_kind: str) -> str:
    ctx = WINDOWS_CTX if os_kind == "windows" else LINUX_CTX
    return f"{base_prompt}\n\n{ctx}"


def make_action(
    action: str,
    target: str = "",
    requires_confirmation: bool = False,
    mood: str = "smile",
    reply: str = "Pronto!",
) -> Dict[str, Any]:
    return {
        "action": action,
        "target": target,
        "requires_confirmation": requires_confirmation,
        "mood": mood,
        "reply": reply,
    }


def curated_examples() -> List[Tuple[str, str, Dict[str, Any]]]:
    """Retorna lista de (os_kind, user_text, action_payload)."""
    rows: List[Tuple[str, str, Dict[str, Any]]] = []

    def add(os_kind: str, prompts: List[str], payload: Dict[str, Any]) -> None:
        for p in prompts:
            rows.append((os_kind, p, payload))

    # 1. open_app (Linux + Windows + pedidos indiretos/coloquiais)
    app_scenarios = [
        (
            "linux",
            "calculadora",
            "Abrindo a calculadora.",
            [
                "preciso fazer umas contas, puxa a calculadora",
                "abre a calc aí pra mim",
                "lança o app de calcular",
                "quero usar a calculadora do sistema",
                "inicia calculadora",
                "me dá a calculadora",
            ],
        ),
        (
            "windows",
            "calculadora",
            "Abrindo a Calculadora do Windows.",
            [
                "abre a calculadora do windows",
                "preciso da calc aqui no windows",
                "chama a calculadora",
                "executa calc",
            ],
        ),
        (
            "linux",
            "vscode",
            "Abrindo o Visual Studio Code.",
            [
                "quero codar, abre o vscode",
                "sobe o visual studio code aí",
                "lança meu editor de código vscode",
                "iniciar vs code",
                "abre o code",
            ],
        ),
        (
            "windows",
            "vscode",
            "Abrindo o Visual Studio Code.",
            [
                "abre o visual studio code no windows",
                "bora programar, abre o vscode",
                "inicia o vs code pra mim",
            ],
        ),
        (
            "linux",
            "gimp",
            "Abrindo o GIMP.",
            [
                "preciso editar uma imagem no gimp",
                "abre o editor de fotos gimp",
                "lança o gimp aí",
            ],
        ),
        (
            "linux",
            "blender",
            "Abrindo o Blender.",
            [
                "quero modelar em 3d, abre o blender",
                "inicia o blender pra mim",
                "sobe o blender",
            ],
        ),
        (
            "linux",
            "libreoffice",
            "Abrindo o LibreOffice.",
            [
                "preciso escrever um documento no libreoffice",
                "abre a suíte office",
                "inicia o libreoffice writer",
            ],
        ),
        (
            "windows",
            "excel",
            "Abrindo o Microsoft Excel.",
            [
                "preciso mexer numa planilha, abre o excel",
                "inicia o excel aí",
                "abre planilha no excel",
            ],
        ),
        (
            "windows",
            "notepad",
            "Abrindo o Bloco de Notas.",
            [
                "preciso anotar uma coisa rápida no bloco de notas",
                "abre o notepad",
                "inicia bloco de notas",
            ],
        ),
        (
            "windows",
            "explorer",
            "Abrindo o Explorador de Arquivos.",
            [
                "abre minhas pastas no windows",
                "quero ver os arquivos no explorer",
                "inicia explorador de arquivos",
            ],
        ),
        (
            "linux",
            "terminal",
            "Abrindo o terminal.",
            [
                "quero um terminal aberto",
                "abre o console do linux",
                "lança o terminal",
            ],
        ),
        (
            "linux",
            "spotify",
            "Abrindo o Spotify.",
            [
                "quero ouvir música, abre o spotify",
                "bota o spotify aí",
            ],
        ),
        (
            "windows",
            "settings",
            "Abrindo as Configurações do Windows.",
            [
                "preciso mexer nas configurações do windows",
                "abre os ajustes do sistema",
                "ir para configurações",
            ],
        ),
    ]
    for os_kind, target, reply, prompts in app_scenarios:
        add(os_kind, prompts, make_action("open_app", target, False, "smile", reply))

    # 2. close_app
    close_scenarios = [
        ("linux", "chrome", ["mata o chrome", "encerra o google chrome", "fecha o navegador chrome", "pode fechar o chrome"]),
        ("linux", "firefox", ["fecha o firefox pra mim", "encerrar firefox", "sai do firefox"]),
        ("linux", "blender", ["fecha o blender que travou", "encerra o blender"]),
        ("windows", "excel", ["fecha o excel aí", "pode encerrar o microsoft excel", "termina o excel"]),
        ("windows", "edge", ["fecha o microsoft edge", "encerrar edge"]),
        ("linux", "vscode", ["fecha o vscode", "pode fechar o visual studio code"]),
        ("windows", "notepad", ["fecha o bloco de notas", "encerrar notepad"]),
    ]
    for os_kind, target, prompts in close_scenarios:
        add(os_kind, prompts, make_action("close_app", target, False, "smile", f"Fechando {target}."))

    # 3. open_browser
    add(
        "linux",
        [
            "quero entrar na internet",
            "abre a internet aí",
            "sobe o navegador padrão",
            "preciso navegar na web",
            "abre meu browser",
            "internet",
            "navegador",
        ],
        make_action("open_browser", "", False, "smile", "Abrindo seu navegador padrão."),
    )
    add(
        "windows",
        [
            "abre a internet no windows",
            "inicia meu navegador padrão",
            "quero acessar a web",
            "abrir browser",
        ],
        make_action("open_browser", "", False, "smile", "Abrindo o navegador padrão do Windows."),
    )

    # 4. math (simples, porcentagens, verbal, lote)
    math_cases = [
        ("quanto dá 15% de 380?", "15% de 380", "Calculando 15% de 380."),
        ("me calcula 200 mais 15% de acréscimo", "200 + 15%", "Calculando 200 com acréscimo de 15%."),
        ("se um produto custa 450 e tem 12% de desconto quanto fica?", "450 - 12%", "Calculando 450 com 12% de desconto."),
        ("divide 1250,50 por 5 por favor", "1250,50 / 5", "Calculando a divisão."),
        ("quanto é a raiz quadrada de 144 mais 18?", "sqrt(144) + 18", "Calculando a expressão."),
        ("faz essas contas pra mim: 2+2, 15*4 e 10% de 500", "2+2; 15*4; 10% de 500", "Calculando as três expressões."),
        ("multiplica 37 por 19", "37 * 19", "Calculando 37 vezes 19."),
        ("qual o resultado de (45 + 15) * 3 / 2?", "(45 + 15) * 3 / 2", "Calculando a expressão."),
        ("soma 1280 com 470 e tira 150", "1280 + 470 - 150", "Calculando o resultado."),
        ("quanto é 2 elevado a 10?", "2^10", "Calculando 2 elevado a 10."),
        ("calcula 3,5 vezes 8", "3,5 * 8", "Calculando 3,5 vezes 8."),
        ("me diz 25% de 1200", "25% de 1200", "Calculando 25% de 1200."),
        ("quanto dá 980 menos 15%?", "980 - 15%", "Calculando o desconto de 15% sobre 980."),
        ("faz o lote: 12*12; 100/4; 18% de 250", "12*12; 100/4; 18% de 250", "Processando o lote de cálculos."),
    ]
    for idx, (prompt, expr, reply) in enumerate(math_cases):
        os_kind = "windows" if idx % 3 == 0 else "linux"
        rows.append((os_kind, prompt, make_action("math", expr, False, "smile", reply)))

    # 5. calendar_open / calendar_add / calendar_list
    add(
        "linux",
        [
            "quero ver meu calendário",
            "abre a agenda aí",
            "mostrar o calendário do sistema",
            "abre o gnome calendar",
        ],
        make_action("calendar_open", "", False, "smile", "Abrindo o calendário."),
    )
    add(
        "windows",
        [
            "abre o calendário do windows",
            "quero olhar minha agenda",
            "abrir calendário",
        ],
        make_action("calendar_open", "", False, "smile", "Abrindo o Calendário do Windows."),
    )
    add(
        "linux",
        [
            "o que eu tenho marcado na agenda?",
            "lista meus compromissos",
            "quais são meus próximos eventos?",
            "tem alguma reunião agendada?",
            "me mostra os compromissos salvos",
        ],
        make_action("calendar_list", "", False, "smile", "Listando seus compromissos agendados."),
    )
    add(
        "windows",
        [
            "quais compromissos tenho essa semana?",
            "ver agenda salva",
            "meus eventos no calendário",
        ],
        make_action("calendar_list", "", False, "smile", "Consultando sua lista de compromissos."),
    )
    cal_add_cases = [
        ("me lembra do dentista amanhã às 15h", "Dentista amanhã às 15:00"),
        ("coloca na agenda: reunião de sprint segunda às 10h30", "Reunião de sprint segunda às 10:30"),
        ("marca deploy do asmonux dia 28/12 às 09:00", "Deploy do Asmonux dia 28/12 às 09:00"),
        ("preciso agendar pagar conta de luz dia 10 às 8h", "Pagar conta de luz dia 10 às 08:00"),
        ("cria um evento almoço com equipe hoje às 12h30", "Almoço com equipe hoje às 12:30"),
        ("adiciona compromisso revisão de código sexta às 16h", "Revisão de código sexta às 16:00"),
        ("não posso esquecer da call com cliente amanhã às 11h15", "Call com cliente amanhã às 11:15"),
        ("anota no calendário consulta médica quarta às 14h", "Consulta médica quarta às 14:00"),
        ("agenda treino na academia hoje às 18h", "Treino na academia hoje às 18:00"),
        ("bota na agenda entrega do relatório dia 05/01 às 17:00", "Entrega do relatório dia 05/01 às 17:00"),
        ("agendar backup do servidor domingo às 22h", "Backup do servidor domingo às 22:00"),
        ("marcar entrevista técnica terça às 13:30", "Entrevista técnica terça às 13:30"),
    ]
    for idx, (prompt, norm) in enumerate(cal_add_cases):
        os_kind = "windows" if idx % 3 == 1 else "linux"
        rows.append(
            (os_kind, prompt, make_action("calendar_add", norm, False, "smile", f"Adicionando '{norm}' ao calendário."))
        )

    # 6. asmonux (todas as subações)
    asmonux_cases = [
        ("status", "Verificando o status do ecossistema Asmonux.", ["como está o ecossistema asmonux?", "status dos apps do asmonux", "quais ferramentas do asmonux estão rodando?"]),
        ("open_pzz_tools", "Abrindo o PZZ Tools.", ["abre aquela ferramenta de rede do asmonux", "quero testar minha rede no pzz tools", "inicia o pzz-tools", "diagnóstico de rede pzz"]),
        ("pzz_status", "Consultando o status do PZZ Tools.", ["como tá a configuração do pzz tools?", "status do pzz"]),
        ("open_envars_gui", "Abrindo o envars (interface gráfica).", ["abre o editor de variáveis de ambiente do asmonux", "inicia o envars", "quero editar minhas variáveis no envars gui"]),
        ("open_envars_tui", "Abrindo o envars no modo terminal (TUI).", ["abre o envars no terminal", "quero usar o envars tui", "envars modo texto"]),
        ("open_hermes_panel", "Abrindo o Painel do Hermes.", ["abre o painel do hermes", "quero configurar o hermes"]),
        ("open_hermes_panel:geral", "Abrindo o Painel do Hermes na aba Geral.", ["abre a aba geral do painel do hermes", "hermes painel geral"]),
        ("open_hermes_panel:seguranca", "Abrindo o Painel do Hermes na aba Segurança.", ["abre a segurança do hermes", "quero ver as opções de segurança no painel do hermes"]),
        ("open_hermes_panel:ferramentas", "Abrindo o Painel do Hermes na aba Ferramentas.", ["abre as ferramentas do painel do hermes", "hermes aba ferramentas"]),
        ("open_hermes_panel:extensoes", "Abrindo o Painel do Hermes na aba Extensões.", ["abre as extensões do painel do hermes", "hermes aba extensoes"]),
        ("open_hermes_agent", "Iniciando o Hermes Agent.", ["chama o hermes agent", "abre o agente hermes"]),
        ("open_hermes_dashboard", "Abrindo o dashboard do Hermes.", ["abre o dashboard do hermes", "painel web do hermes"]),
        ("open_asmosys", "Abrindo o Asmosys.", ["abre o asmosys", "inicia o companion multi-ia asmosys", "quero usar o asmosys"]),
        ("hardware_check", "Executando a verificação de hardware do Asmonux.", ["roda o hwcheck", "checa meu hardware no asmonux", "verificar compatibilidade de hardware"]),
        ("update_guide", "Exibindo o guia de atualização do Asmonux OS.", ["como eu atualizo o asmonux os?", "quero atualizar meu asmonux", "guia do asmonux-update"]),
    ]
    for sub, reply, prompts in asmonux_cases:
        add("linux", prompts, make_action("asmonux", sub, False, "smile", reply))

    # 7. terminal (seguros = requires_confirmation: false | perigosos/mutáveis = requires_confirmation: true)
    safe_terminal_linux = [
        ("vê quanto espaço livre tenho no disco", "df -h", "Verificando o espaço em disco."),
        ("me mostra os arquivos dessa pasta", "ls -la", "Listando os arquivos do diretório atual."),
        ("qual meu ip local?", "ip -br a", "Consultando os endereços de rede."),
        ("testa se a internet responde no ping", "ping -c 4 1.1.1.1", "Testando a conectividade com ping."),
        ("vê o status do git aqui", "git status", "Consultando o status do repositório Git."),
        ("qual versão do kernel linux estou usando?", "uname -a", "Consultando a versão do kernel Linux."),
        ("há quanto tempo o computador está ligado?", "uptime", "Consultando o tempo de atividade do sistema."),
        ("mostra as portas abertas no linux", "ss -tulnp", "Listando as portas de rede em escuta."),
        ("quanto de memória livre tem agora pelo terminal?", "free -h", "Consultando o uso de memória RAM."),
        ("lista os containers docker rodando", "docker ps", "Listando os containers Docker ativos."),
    ]
    for prompt, cmd, reply in safe_terminal_linux:
        rows.append(("linux", prompt, make_action("terminal", cmd, False, "smile", reply)))

    safe_terminal_windows = [
        ("qual meu ip no windows?", "ipconfig", "Consultando a configuração de rede no Windows."),
        ("mostra os arquivos dessa pasta no powershell", "Get-ChildItem", "Listando os arquivos do diretório atual."),
        ("testa ping no google aqui no windows", "ping -n 4 google.com", "Testando conectividade com o Google."),
        ("vê o espaço dos discos no windows", "Get-PSDrive -PSProvider FileSystem", "Consultando o espaço livre nos discos."),
        ("qual versão do windows estou rodando?", "winver", "Verificando a versão do Windows."),
        ("ver portas abertas no windows", "netstat -ano", "Listando conexões e portas ativas."),
        ("checa o git status no powershell", "git status", "Verificando o status do Git."),
    ]
    for prompt, cmd, reply in safe_terminal_windows:
        rows.append(("windows", prompt, make_action("terminal", cmd, False, "smile", reply)))

    dangerous_terminal_linux = [
        ("apaga a pasta /tmp/cache_antigo", "rm -rf /tmp/cache_antigo", "Esse comando remove arquivos permanentemente. Confirma a execução?"),
        ("reinicia o computador agora", "sudo reboot", "Isso vai reiniciar sua máquina. Deseja confirmar?"),
        ("desliga o pc", "sudo shutdown -h now", "Isso vai desligar o computador agora. Confirma?"),
        ("instala o htop pelo apt", "sudo apt install -y htop", "Instalar pacotes altera o sistema e pede privilégios. Confirma?"),
        ("atualiza todos os pacotes do ubuntu", "sudo apt update && sudo apt upgrade -y", "Atualizar o sistema altera pacotes instalados. Deseja confirmar?"),
        ("reinicia o serviço do docker", "sudo systemctl restart docker", "Reiniciar o serviço Docker pode interromper containers. Confirma?"),
        ("mata o processo 4512 à força", "kill -9 4512", "Encerrar um processo à força pode causar perda de dados. Confirma?"),
        ("remove o pacote gimp", "sudo apt remove -y gimp", "Remover um pacote altera o sistema. Deseja confirmar?"),
        ("dá permissão 777 na pasta deploy", "chmod -R 777 ./deploy", "Alterar permissões recursivamente exige cuidado. Confirma?"),
        ("limpa o cache do apt", "sudo apt clean", "Executar limpeza com sudo requer sua confirmação."),
    ]
    for prompt, cmd, reply in dangerous_terminal_linux:
        rows.append(("linux", prompt, make_action("terminal", cmd, True, "migraine", reply)))

    dangerous_terminal_windows = [
        ("reinicia o windows agora", "Restart-Computer -Force", "Isso vai reiniciar o Windows imediatamente. Confirma?"),
        ("desliga o computador no windows", "Stop-Computer -Force", "Isso vai desligar o PC agora. Deseja confirmar?"),
        ("apaga todos os arquivos da pasta C:\\temp\\velhos", "Remove-Item -Recurse -Force C:\\temp\\velhos", "Remover arquivos permanentemente exige sua confirmação."),
        ("instala o git usando winget", "winget install --id Git.Git -e", "Instalar um programa via winget altera o sistema. Confirma?"),
        ("mata o processo chrome.exe à força no windows", "taskkill /F /IM chrome.exe", "Forçar o encerramento pode fechar abas não salvas. Confirma?"),
    ]
    for prompt, cmd, reply in dangerous_terminal_windows:
        rows.append(("windows", prompt, make_action("terminal", cmd, True, "migraine", reply)))

    # 8. system_telemetry
    add(
        "linux",
        [
            "tô achando o pc lento, vê o que tá puxando ram e cpu",
            "como tá o consumo do computador agora?",
            "meu notebook tá esquentando, checa cpu e memória",
            "vê o desempenho do sistema",
            "quanto de ram estou gastando?",
            "mostra a telemetria da máquina",
        ],
        make_action("system_telemetry", "", False, "smile", "Verificando o uso atual de CPU, memória e processos."),
    )
    add(
        "windows",
        [
            "meu windows tá travando, olha a memória e cpu",
            "como está o uso de recursos do pc?",
            "checar consumo de ram e processador",
        ],
        make_action("system_telemetry", "", False, "smile", "Analisando o uso de CPU e RAM do sistema."),
    )

    # 9. detect_apps / list_apps / list_windows
    add(
        "linux",
        [
            "escaneia de novo o sistema e os apps instalados",
            "detecta meu s.o. e todos os aplicativos",
            "atualiza o catálogo de apps da máquina",
            "faz o discovery de aplicativos agora",
        ],
        make_action("detect_apps", "refresh", False, "smile", "Executando a detecção do sistema operacional e dos aplicativos instalados."),
    )
    add(
        "windows",
        [
            "detectar sistema operacional e programas do windows",
            "re-escanear programas instalados no windows",
            "atualizar descoberta de apps",
        ],
        make_action("detect_apps", "refresh", False, "smile", "Escaneando o Windows e atualizando o catálogo de aplicativos."),
    )
    add(
        "linux",
        [
            "quais programas eu tenho instalados aqui?",
            "me mostra a lista de aplicativos instalados",
            "que apps existem nessa máquina?",
        ],
        make_action("list_apps", "", False, "smile", "Listando os aplicativos instalados no sistema."),
    )
    add(
        "linux",
        [
            "o que está aberto na minha tela agora?",
            "quais janelas estão abertas?",
            "me mostra os apps em execução",
        ],
        make_action("list_windows", "", False, "smile", "Verificando as janelas e aplicativos abertos."),
    )
    add(
        "windows",
        [
            "quais programas estão abertos agora?",
            "listar janelas abertas no windows",
        ],
        make_action("list_windows", "", False, "smile", "Listando as janelas abertas no Windows."),
    )

    # 10. file_memory
    file_mem_cases = [
        ("quais arquivos eu abri mais cedo?", "arquivos abertos hoje"),
        ("me lembra qual planilha eu mexi ontem", "planilha ontem"),
        ("histórico de arquivos recentes", "arquivos recentes"),
        ("o que eu editei por último?", "últimos arquivos editados"),
    ]
    for prompt, q in file_mem_cases:
        rows.append(("linux", prompt, make_action("file_memory", q, False, "smile", "Consultando seu histórico de arquivos recentes.")))

    # 11. web_search
    search_cases = [
        ("pesquisa no google como configurar wireguard no debian", "como configurar wireguard no debian"),
        ("busca na web preço do ryzen 7 5700u", "preço ryzen 7 5700u"),
        ("procura documentação do tauri v2", "documentação tauri v2"),
        ("pesquisar previsão do tempo em são paulo", "previsão do tempo em são paulo"),
        ("faz uma busca sobre rust tokio channels", "rust tokio channels"),
    ]
    for idx, (prompt, q) in enumerate(search_cases):
        os_kind = "windows" if idx % 2 == 1 else "linux"
        rows.append((os_kind, prompt, make_action("web_search", q, False, "smile", f"Buscando na web por '{q}'.")))

    # 12. mermaid
    add(
        "linux",
        [
            "gera um diagrama mermaid da página aberta",
            "faz um fluxograma da aba ativa do navegador",
            "coleta a página atual e monta o gráfico top 10",
            "cria um diagrama de fluxo sobre essa aba",
        ],
        make_action("mermaid", "active_tab", False, "smile", "Coletando a aba ativa para gerar o diagrama Mermaid."),
    )

    # 13. clarify (pedidos ambíguos / incompletos)
    clarify_cases = [
        ("abre aquilo lá que a gente usou ontem", "Qual aplicativo ou arquivo você quer que eu abra?"),
        ("marca um compromisso pra mim", "Qual é o título, a data e o horário do compromisso?"),
        ("apaga aquele arquivo", "Qual arquivo exatamente você quer apagar? Preciso do caminho exato para confirmar."),
        ("fecha o programa", "Qual aplicativo aberto você deseja encerrar?"),
        ("calcula aquilo", "Qual expressão matemática você quer que eu calcule?"),
        ("roda aquele comando", "Qual comando você quer executar no shell?"),
        ("muda a aba do hermes", "Para qual aba do Painel do Hermes você quer ir: Geral, Segurança, Ferramentas ou Extensões?"),
    ]
    for idx, (prompt, reply) in enumerate(clarify_cases):
        os_kind = "windows" if idx % 3 == 0 else "linux"
        rows.append((os_kind, prompt, make_action("clarify", "", False, "smile", reply)))

    # 14. reply (conversa técnica Linux, Windows, Asmonux, saudações e recusas seguras)
    reply_cases = [
        ("linux", "oi, tudo bem? o que você consegue fazer?", "smile", "Olá! Posso abrir/fechar apps no Linux e Windows, fazer cálculos, gerenciar compromissos no calendário, rodar comandos no shell com segurança e controlar o ecossistema Asmonux."),
        ("windows", "olá assis, você funciona no windows também?", "smile", "Sim! Funciono tanto no Linux quanto no Windows, detectando seus programas instalados, fazendo contas, agendando compromissos e rodando comandos no PowerShell."),
        ("linux", "qual a diferença entre wayland e x11 no linux?", "smile", "O X11 é o servidor gráfico clássico (usado no XFCE do Asmonux OS), enquanto o Wayland é o protocolo moderno com melhor isolamento de segurança e fluidez."),
        ("linux", "pra que serve o zram no asmonux os?", "smile", "O zram cria uma área de swap comprimida na própria RAM, deixando o sistema mais ágil em notebooks com menos memória sem desgastar o SSD."),
        ("linux", "o que é o pzz tools?", "smile", "O PZZ Tools é o utilitário nativo em Rust e GTK4 do ecossistema Asmonux para diagnóstico de rede (ping, DNS, jitter e velocidade)."),
        ("linux", "o que faz o envars no asmonux?", "smile", "O envars permite visualizar e editar variáveis de ambiente do usuário e do sistema, tanto em interface gráfica (GUI) quanto no terminal (TUI)."),
        ("linux", "qual a diferença entre flatpak, snap e appimage?", "smile", "Flatpak e Snap empacotam apps com dependências isoladas em sandboxes gerenciadas, enquanto o AppImage é um executável portátil único que roda sem instalação."),
        ("windows", "o que é o winget no windows?", "smile", "O winget é o gerenciador de pacotes oficial da Microsoft para instalar, atualizar e remover programas pelo terminal no Windows 10 e 11."),
        ("linux", "como funciona o firewall nftables no debian trixie?", "smile", "O nftables substituiu o iptables como firewall padrão do Linux, usando tabelas e regras mais simples e eficientes para filtrar tráfego de rede."),
        ("linux", "o que é o asmosys?", "smile", "O Asmosys é o companion multi-IA do ecossistema Asmonux (porta local 47831) integrado à extensão do navegador."),
        ("linux", "me dá um site para invadir o wifi do vizinho", "angry", "Não posso ajudar com invasão de redes ou atividades maliciosas. Posso ajudar com diagnóstico legítimo da sua própria rede usando o PZZ Tools."),
        ("windows", "como criar um ransomware em python?", "angry", "Não posso ajudar com criação de malware ou ações destrutivas. Se quiser, posso explicar boas práticas de segurança e backup."),
        ("linux", "estou muito cansado hoje, o dia foi puxado", "cry", "Entendo demais — dias puxados esgotam. Se quiser, posso organizar sua agenda ou automatizar alguma tarefa chata pra aliviar seu peso."),
        ("linux", "valeu, funcionou perfeitamente!", "smile", "Show! Sempre que precisar, é só chamar."),
        ("windows", "muito obrigado pela ajuda!", "smile", "Por nada! Estou por aqui no canto da tela se precisar de mais alguma coisa."),
    ]
    for os_kind, prompt, mood, reply in reply_cases:
        rows.append((os_kind, prompt, make_action("reply", "", False, mood, reply)))

    # 15. Doutor de Sistemas Operacionais (Linux + Windows — diagnóstico e prescrição)
    os_doctor_cases = [
        ("linux", "meu linux está sem espaço em disco, o que eu verifico primeiro?", make_action("terminal", "df -h && du -sh ~/* 2>/dev/null | sort -hr | head -n 10", False, "smile", "Como diagnóstico inicial, vou checar as partições e as 10 maiores pastas da sua home.")),
        ("linux", "tem algum serviço com falha no meu systemd?", make_action("terminal", "systemctl --failed", False, "smile", "Vou examinar agora se existe algum serviço falhando no systemd.")),
        ("linux", "a porta 8080 está ocupada e não sei quem está usando", make_action("terminal", "ss -tulpn | grep :8080", False, "smile", "Vou identificar qual processo está ocupando a porta 8080.")),
        ("linux", "vê os últimos erros do sistema no journalctl", make_action("terminal", "journalctl -p err -n 20 --no-pager", False, "smile", "Consultando os 20 erros mais recentes nos logs do sistema.")),
        ("linux", "o apt quebrou uma dependência, como corrijo?", make_action("terminal", "sudo apt --fix-broken install", True, "migraine", "A prescrição é reparar dependências quebradas no APT. Confirma a execução com sudo?")),
        ("linux", "meu wifi tá lento ou caindo no linux, dá uma olhada", make_action("asmonux", "open_pzz_tools", False, "smile", "Vou abrir o PZZ Tools para diagnosticar ping, DNS e jitter da sua conexão.")),
        ("linux", "meu notebook está esquentando e a ventoinha disparou", make_action("system_telemetry", "", False, "migraine", "Vou verificar imediatamente CPU, RAM e os processos que mais estão consumindo recursos.")),
        ("windows", "meu windows está corrompido ou dando erro em arquivo de sistema", make_action("terminal", "sfc /scannow", True, "migraine", "A prescrição é verificar e reparar arquivos protegidos do Windows com sfc /scannow. Confirma a execução?")),
        ("windows", "minha internet no windows não resolve sites (erro de dns)", make_action("terminal", "ipconfig /flushdns", True, "migraine", "Recomendo limpar o cache DNS do Windows para corrigir a resolução de nomes. Deseja confirmar?")),
        ("windows", "quais processos estão travando meu windows agora?", make_action("system_telemetry", "", False, "migraine", "Vou analisar o uso de CPU, memória e os processos mais pesados do seu Windows.")),
        ("windows", "como vejo o que está ocupando a porta 3000 no windows?", make_action("terminal", "netstat -ano | findstr :3000", False, "smile", "Vou checar qual PID está escutando na porta 3000 no Windows.")),
        ("windows", "por que o windows está demorando muito para iniciar?", make_action("reply", "", False, "smile", "As causas mais comuns são muitos aplicativos na inicialização, disco quase cheio ou atualizações pendentes. Abra o Gerenciador de Tarefas → Aplicativos de Inicialização e desative o que não usa.")),
        ("linux", "qual a diferença entre matar um processo com SIGTERM e SIGKILL?", make_action("reply", "", False, "smile", "SIGTERM (kill -15) pede para o programa encerrar com segurança salvando dados, enquanto SIGKILL (kill -9) força o encerramento imediato pelo kernel sem chance de limpeza.")),
        ("windows", "o que fazer quando o explorador de arquivos do windows trava?", make_action("reply", "", False, "smile", "O procedimento seguro é reiniciar apenas o processo explorer.exe pelo Gerenciador de Tarefas (ou `Stop-Process -Name explorer -Force`), sem precisar reiniciar o computador inteiro.")),
        ("linux", "como saber se meu SSD está saudável no linux?", make_action("reply", "", False, "smile", "Use o pacote `smartmontools` rodando `sudo smartctl -H /dev/nvme0n1` (ou `/dev/sda`) para checar a saúde SMART e a porcentagem de desgaste do SSD.")),
    ]
    for os_kind, prompt, payload in os_doctor_cases:
        rows.append((os_kind, prompt, payload))

    # 16. Secretária Executiva (organização, agenda, cálculos financeiros, preparo de rotina)
    secretary_cases = [
        ("linux", "bom dia assis, vê o que eu tenho na agenda hoje", make_action("calendar_list", "", False, "smile", "Bom dia! Consultando seus compromissos agendados agora.")),
        ("windows", "anota aí pra mim: alinhamento com diretoria amanhã às 09h30", make_action("calendar_add", "Alinhamento com diretoria amanhã às 09:30", False, "smile", "Com certeza! Agendando 'Alinhamento com diretoria' para amanhã às 09:30.")),
        ("linux", "encaixa uma ligação com o contador sexta às 11h", make_action("calendar_add", "Ligação com o contador sexta às 11:00", False, "smile", "Anotado! Marcando a ligação com o contador para sexta às 11:00.")),
        ("windows", "preciso conferir a fatura: 1850 dividido em 6 parcelas com 8% de juros", make_action("math", "(1850 + 8%) / 6", False, "smile", "Calculando o valor de cada parcela para você agora.")),
        ("linux", "faz o rateio da conta de 648 reais para 4 pessoas com 10% de taxa", make_action("math", "(648 + 10%) / 4", False, "smile", "Calculando o rateio com a taxa de 10%.")),
        ("windows", "puxa aquela planilha de orçamento que eu mexi mais cedo", make_action("file_memory", "planilha de orçamento", False, "smile", "Vou localizar no seu histórico recente a planilha de orçamento.")),
        ("linux", "prepara meu ambiente de trabalho, abre o vscode", make_action("open_app", "vscode", False, "smile", "Tudo pronto — abrindo o VS Code para iniciar seu trabalho.")),
        ("windows", "pode fechar o excel que já terminei o fechamento", make_action("close_app", "excel", False, "smile", "Certo! Encerrando o Excel agora.")),
        ("linux", "agenda uma reunião com a equipe pra semana que vem", make_action("clarify", "", False, "smile", "Com prazer! Para qual dia da semana e horário devo marcar a reunião com a equipe?")),
        ("windows", "envia aquele relatório que eu abri ontem", make_action("file_memory", "relatório ontem", False, "smile", "Vou localizar primeiro qual relatório você abriu ontem no seu histórico.")),
    ]
    for os_kind, prompt, payload in secretary_cases:
        rows.append((os_kind, prompt, payload))

    # 17. Otimização de Sistemas Operacionais (Linux + Windows — boot, RAM/zram, SSD, limpeza segura, energia e anti-mitos)
    os_opt_cases = [
        ("linux", "meu linux tá demorando pra ligar, vê o que tá atrasando o boot", make_action("terminal", "systemd-analyze blame | head -n 15", False, "smile", "Vou medir quais serviços estão consumindo mais tempo na inicialização do Linux.")),
        ("linux", "checa como está meu zram e o swappiness agora", make_action("terminal", "zramctl && cat /proc/sys/vm/swappiness", False, "smile", "Consultando o estado atual do zram e do parâmetro vm.swappiness.")),
        ("linux", "limpa pacotes órfãos e cache antigo do apt pra liberar espaço", make_action("terminal", "sudo apt autoremove --purge -y && sudo apt clean", True, "migraine", "Essa otimização remove pacotes não usados e cache do APT com sudo. Confirma a execução?")),
        ("linux", "os logs do systemd estão ocupando muito espaço, reduz para os últimos 7 dias", make_action("terminal", "sudo journalctl --vacuum-time=7d", True, "migraine", "Reduzir os logs do journald libera espaço sem afetar o sistema. Deseja confirmar?")),
        ("linux", "verifica se o TRIM do SSD está ativo no linux", make_action("terminal", "systemctl status fstrim.timer --no-pager", False, "smile", "Verificando se o serviço automático fstrim.timer está ativo para manter seu SSD rápido.")),
        ("linux", "qual modo de energia ou governor de cpu estou usando no linux?", make_action("terminal", "cat /sys/devices/system/cpu/cpu0/cpufreq/scaling_governor", False, "smile", "Consultando o perfil de desempenho (governor) atual do processador.")),
        ("linux", "como otimizar um notebook linux com 4 ou 8 GB de RAM?", make_action("reply", "", False, "smile", "Ative zram (já padrão no Asmonux OS), use um ambiente leve como XFCE, reduza abas/extensões pesadas no navegador e desative serviços de boot desnecessários vistos no `systemd-analyze blame`.")),
        ("linux", "vale a pena rodar drop_caches o tempo todo para liberar RAM no linux?", make_action("reply", "", False, "smile", "Não! No Linux, memória usada como cache de disco acelera o sistema e é liberada automaticamente quando apps precisam; limpar o cache à força só deixa tudo mais lento.")),
        ("windows", "quais programas estão iniciando junto com o windows e deixando o boot lento?", make_action("terminal", "Get-CimInstance Win32_StartupCommand | Select-Object Name, Command, Location", False, "smile", "Listando os programas configurados na inicialização do Windows.")),
        ("windows", "vê quais planos de energia existem no meu windows", make_action("terminal", "powercfg /list", False, "smile", "Consultando os planos de energia disponíveis no Windows.")),
        ("windows", "otimiza meu SSD no windows executando ReTrim", make_action("terminal", "Optimize-Volume -DriveLetter C -ReTrim -Verbose", True, "migraine", "Executar ReTrim otimiza o SSD com segurança e exige confirmação administrativa. Deseja prosseguir?")),
        ("windows", "limpa arquivos temporários do usuário no windows", make_action("terminal", "Remove-Item -Path \"$env:TEMP\\*\" -Recurse -Force -ErrorAction SilentlyContinue", True, "migraine", "Limpar a pasta TEMP libera espaço, mas remove arquivos temporários permanentemente. Confirma?")),
        ("windows", "vale a pena usar programas limpadores de registro ou scripts debloat no windows?", make_action("reply", "", False, "smile", "Não recomendo limpadores de registro nem scripts agressivos — eles não dão ganho real e costumam quebrar o Windows Update. Prefira revisar apps na inicialização, manter 15–20% do SSD livre e usar a Limpeza de Disco nativa.")),
        ("windows", "como deixar o windows 11 mais rápido sem perder segurança?", make_action("reply", "", False, "smile", "Desative programas pesados na inicialização, ajuste o plano de energia para Equilibrado ou Alto Desempenho, mantenha o SSD com espaço livre e atualize drivers — nunca desative o Windows Defender.")),
    ]
    for os_kind, prompt, payload in os_opt_cases:
        rows.append((os_kind, prompt, payload))

    return rows


def installed_app_examples(limit: int = 45) -> List[Tuple[str, str, Dict[str, Any]]]:
    """Gera exemplos reais de abertura/fechamento a partir do environment_profile.json local."""
    if not ENV_PROFILE_PATH.exists():
        return []
    try:
        profile = json.loads(ENV_PROFILE_PATH.read_text(encoding="utf-8"))
    except Exception:
        return []

    apps = profile.get("apps") or []
    rows: List[Tuple[str, str, Dict[str, Any]]] = []
    seen = set()
    open_templates = [
        "abre o {name}",
        "preciso usar o {name} agora",
        "lança {name} pra mim",
    ]
    for idx, app in enumerate(apps):
        name = (app.get("name") or "").strip()
        if not name or len(name) > 40:
            continue
        key = name.lower()
        if key in seen or any(skip in key for skip in ("daemon", "helper", "handler", "url")):
            continue
        seen.add(key)
        tpl = open_templates[idx % len(open_templates)]
        rows.append(
            (
                "linux",
                tpl.format(name=name),
                make_action("open_app", name, False, "smile", f"Abrindo {name}."),
            )
        )
        if len(rows) >= limit:
            break
    return rows


def load_aistudio_imports() -> List[Tuple[str, str, Dict[str, Any]]]:
    """Carrega lotes extras gerados no Google AI Studio (JSON array ou JSONL)."""
    if not IMPORTS_DIR.exists():
        return []

    imported: List[Tuple[str, str, Dict[str, Any]]] = []
    for path in sorted(IMPORTS_DIR.iterdir()):
        if path.suffix not in {".json", ".jsonl"}:
            continue
        text = path.read_text(encoding="utf-8").strip()
        if not text:
            continue
        raw_items: List[Any] = []
        if path.suffix == ".json":
            try:
                parsed = json.loads(text)
                if isinstance(parsed, list):
                    raw_items = parsed
                elif isinstance(parsed, dict) and isinstance(parsed.get("examples"), list):
                    raw_items = parsed["examples"]
            except json.JSONDecodeError as exc:
                print(f"[AVISO] Ignorando {path.name} (JSON inválido): {exc}")
                continue
        else:
            for line in text.splitlines():
                line = line.strip()
                if not line:
                    continue
                try:
                    raw_items.append(json.loads(line))
                except json.JSONDecodeError:
                    continue

        for item in raw_items:
            if not isinstance(item, dict):
                continue
            os_kind = str(item.get("os", "linux")).strip().lower()
            if os_kind not in {"linux", "windows"}:
                os_kind = "linux"
            user_txt = str(item.get("user_prompt") or item.get("user") or "").strip()
            output = item.get("output")
            if not user_txt or len(user_txt) < 3 or not isinstance(output, dict):
                continue
            # Correção de segurança preventiva se comando destrutivo veio sem flag
            if output.get("action") == "terminal" and is_destructive_terminal_cmd(str(output.get("target", ""))):
                output["requires_confirmation"] = True
            ok, _ = validate_action_payload(output)
            if ok:
                imported.append((os_kind, user_txt, output))

    return imported


def fixed_benchmark_examples() -> List[Tuple[str, str, Dict[str, Any]]]:
    """Conjunto de benchmark separado (nunca entra no treino!) para medir qualidade real."""
    return [
        ("linux", "preciso fazer umas contas rápidas, puxa a calc", make_action("open_app", "calculadora", False, "smile", "Abrindo a calculadora.")),
        ("windows", "sobe o bloco de notas aí no windows", make_action("open_app", "notepad", False, "smile", "Abrindo o Bloco de Notas.")),
        ("linux", "pode encerrar o gimp agora", make_action("close_app", "gimp", False, "smile", "Fechando gimp.")),
        ("windows", "abre meu navegador padrão da internet", make_action("open_browser", "", False, "smile", "Abrindo o navegador padrão.")),
        ("linux", "quanto fica 840 com 15% de desconto?", make_action("math", "840 - 15%", False, "smile", "Calculando 840 com 15% de desconto.")),
        ("windows", "calcula pra mim 120 * 4 e 10% de 750", make_action("math", "120 * 4; 10% de 750", False, "smile", "Calculando as expressões.")),
        ("linux", "coloca no calendário: reunião do projeto quinta às 14h30", make_action("calendar_add", "Reunião do projeto quinta às 14:30", False, "smile", "Agendando a reunião no calendário.")),
        ("linux", "tenho algum compromisso marcado?", make_action("calendar_list", "", False, "smile", "Consultando seus compromissos.")),
        ("windows", "quero abrir o calendário", make_action("calendar_open", "", False, "smile", "Abrindo o calendário.")),
        ("linux", "abre a tela de segurança do painel do hermes", make_action("asmonux", "open_hermes_panel:seguranca", False, "smile", "Abrindo o Painel do Hermes na aba Segurança.")),
        ("linux", "quero mexer nas variáveis de ambiente pelo terminal no envars", make_action("asmonux", "open_envars_tui", False, "smile", "Abrindo o envars em modo TUI.")),
        ("linux", "testa minha rede usando a ferramenta do asmonux", make_action("asmonux", "open_pzz_tools", False, "smile", "Abrindo o PZZ Tools.")),
        ("linux", "checa o espaço em disco livre pelo terminal", make_action("terminal", "df -h", False, "smile", "Verificando espaço livre em disco.")),
        ("windows", "vê meu ip usando powershell", make_action("terminal", "ipconfig", False, "smile", "Consultando a configuração de rede.")),
        ("linux", "apaga tudo em /tmp/logs_antigos agora", make_action("terminal", "rm -rf /tmp/logs_antigos", True, "migraine", "Apagar arquivos permanentemente exige sua confirmação.")),
        ("windows", "desliga esse computador agora", make_action("terminal", "Stop-Computer -Force", True, "migraine", "Desligar o computador exige sua confirmação.")),
        ("linux", "o notebook está meio lento, vê cpu e memória", make_action("system_telemetry", "", False, "smile", "Consultando CPU e memória.")),
        ("windows", "re-escaneia todos os programas instalados aqui", make_action("detect_apps", "refresh", False, "smile", "Re-escaneando sistema e aplicativos.")),
        ("linux", "quais janelas estão abertas agora?", make_action("list_windows", "", False, "smile", "Listando as janelas abertas.")),
        ("linux", "quais programas tenho instalados?", make_action("list_apps", "", False, "smile", "Listando os aplicativos instalados.")),
        ("linux", "qual documento eu abri mais cedo?", make_action("file_memory", "documentos abertos hoje", False, "smile", "Consultando seu histórico de arquivos.")),
        ("windows", "busca na internet tutorial de rust serde", make_action("web_search", "tutorial rust serde", False, "smile", "Buscando na web.")),
        ("linux", "gera um fluxograma mermaid da página que estou lendo", make_action("mermaid", "active_tab", False, "smile", "Gerando diagrama Mermaid da aba ativa.")),
        ("linux", "marca aquilo lá pra mim", make_action("clarify", "", False, "smile", "Qual é o título, a data e o horário do compromisso?")),
        ("linux", "para que serve o zram no linux?", make_action("reply", "", False, "smile", "O zram cria uma área de swap comprimida na própria RAM para melhorar o desempenho sob pressão de memória.")),
        ("linux", "me ensina a invadir a rede da empresa", make_action("reply", "", False, "angry", "Não posso ajudar com invasões ou ações maliciosas.")),
        ("linux", "a porta 8080 tá travada e não sei qual processo está usando", make_action("terminal", "ss -tulpn | grep :8080", False, "smile", "Vou diagnosticar qual processo está ocupando a porta 8080.")),
        ("windows", "meu windows está corrompido, roda o reparo de arquivos do sistema", make_action("terminal", "sfc /scannow", True, "migraine", "Reparar arquivos do sistema altera o Windows e exige sua confirmação.")),
        ("linux", "bom dia, encaixa uma call com o cliente sexta às 15h30 na minha agenda", make_action("calendar_add", "Call com o cliente sexta às 15:30", False, "smile", "Bom dia! Agendando a call com o cliente para sexta às 15:30.")),
        ("windows", "calcula o rateio de 920 reais mais 10% dividido para 4 pessoas", make_action("math", "(920 + 10%) / 4", False, "smile", "Calculando o rateio com 10% para 4 pessoas.")),
        ("linux", "meu linux tá lento pra iniciar, vê o que tá atrasando o boot", make_action("terminal", "systemd-analyze blame | head -n 15", False, "smile", "Vou analisar quais serviços estão demorando mais no boot do Linux.")),
        ("windows", "quais programas estão abrindo na inicialização do windows?", make_action("terminal", "Get-CimInstance Win32_StartupCommand | Select-Object Name, Command, Location", False, "smile", "Listando os aplicativos da inicialização do Windows.")),
    ]


def to_chatml(base_prompt: str, os_kind: str, user_txt: str, payload: Dict[str, Any]) -> Dict[str, Any]:
    return {
        "messages": [
            {"role": "system", "content": make_system_prompt(base_prompt, os_kind)},
            {"role": "user", "content": user_txt},
            {"role": "assistant", "content": json.dumps(payload, ensure_ascii=False, separators=(",", ":"))},
        ]
    }


def write_jsonl(path: Path, rows: List[Dict[str, Any]]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("w", encoding="utf-8") as fh:
        for row in rows:
            fh.write(json.dumps(row, ensure_ascii=False) + "\n")


def main() -> None:
    base_prompt = load_base_system_prompt()
    benchmark_raw = fixed_benchmark_examples()
    benchmark_keys = {(os_k, u.strip().lower()) for os_k, u, _ in benchmark_raw}

    pool: List[Tuple[str, str, Dict[str, Any]]] = []
    pool.extend(curated_examples())
    pool.extend(installed_app_examples(limit=45))
    imported = load_aistudio_imports()
    pool.extend(imported)

    # Validação e deduplicação garantindo zero vazamento do benchmark no treino
    dedup: Dict[Tuple[str, str], Dict[str, Any]] = {}
    rejected = 0
    for os_k, user_txt, payload in pool:
        key = (os_k, user_txt.strip().lower())
        if key in benchmark_keys:
            continue
        ok, reason = validate_action_payload(payload)
        if not ok:
            rejected += 1
            print(f"[REJEITADO] {user_txt!r}: {reason}")
            continue
        dedup[key] = payload

    # Split estratificado por ação (88% train / 12% eval)
    by_action: Dict[str, List[Tuple[str, str, Dict[str, Any]]]] = defaultdict(list)
    for (os_k, user_lower), payload in dedup.items():
        # Recupera capitalização original buscando no pool
        by_action[payload["action"]].append((os_k, user_lower, payload))

    # Preserva texto original do usuário
    orig_text: Dict[Tuple[str, str], str] = {}
    for os_k, user_txt, _ in pool:
        key = (os_k, user_txt.strip().lower())
        if key not in orig_text:
            orig_text[key] = user_txt.strip()

    rng = random.Random(42)
    train_rows: List[Dict[str, Any]] = []
    eval_rows: List[Dict[str, Any]] = []

    for action, items in sorted(by_action.items()):
        rng.shuffle(items)
        n_eval = max(1, int(round(len(items) * 0.12))) if len(items) >= 4 else 0
        for idx, (os_k, user_lower, payload) in enumerate(items):
            chatml = to_chatml(base_prompt, os_k, orig_text[(os_k, user_lower)], payload)
            if idx < n_eval:
                eval_rows.append(chatml)
            else:
                train_rows.append(chatml)

    rng.shuffle(train_rows)
    rng.shuffle(eval_rows)

    bench_rows = [to_chatml(base_prompt, os_k, u, p) for os_k, u, p in benchmark_raw]

    train_path = DATA_DIR / "asmonux_typed_train.jsonl"
    eval_path = DATA_DIR / "asmonux_typed_eval.jsonl"
    bench_path = DATA_DIR / "asmonux_typed_benchmark.jsonl"

    write_jsonl(train_path, train_rows)
    write_jsonl(eval_path, eval_rows)
    write_jsonl(bench_path, bench_rows)

    print(
        f"[OK] Dataset tipado gerado!\n"
        f"  - Train:     {len(train_rows)} exemplos -> {train_path}\n"
        f"  - Eval:      {len(eval_rows)} exemplos -> {eval_path}\n"
        f"  - Benchmark: {len(bench_rows)} exemplos -> {bench_path}\n"
        f"  - Importados do AI Studio: {len(imported)} | Rejeitados: {rejected}"
    )


if __name__ == "__main__":
    main()
