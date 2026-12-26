import { describe, expect, it, vi, beforeEach } from "vitest";
import { render, screen, fireEvent, waitFor, within } from "@testing-library/react";
import { App } from "./App";

const mockInvoke = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => mockInvoke(...args),
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn().mockResolvedValue(() => {}),
}));

vi.mock("@tauri-apps/plugin-dialog", () => ({
  save: vi.fn().mockResolvedValue("/tmp/test.mmd"),
}));

vi.mock("mermaid", () => ({
  default: {
    initialize: vi.fn(),
    render: vi.fn().mockResolvedValue({ svg: "<svg><text>Diagram</text></svg>" }),
  },
}));

// O widget abre só com o avatar flutuante; o clique nele mostra a caixa rápida, que expande para o painel.
const openQuickBox = async () => {
  fireEvent.click(screen.getByRole("button", { name: "Abrir assistente" }));
  return screen.findByTestId("quick-box");
};
const openPanel = async () => {
  await openQuickBox();
  fireEvent.click(screen.getByRole("button", { name: "Abrir painel completo" }));
};

describe("Asmonux.Assis Widget UI", () => {
  beforeEach(() => {
    mockInvoke.mockReset();
    mockInvoke.mockImplementation((cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "get_config") {
        return Promise.resolve({
          selected_avatar: "smartbot",
          llm_power_mode: "auto",
          always_on_top: true,
          browser_bridge_port: 47891,
          browser_bridge_token: "tok-123",
        });
      }
      if (cmd === "get_llm_status") {
        return Promise.resolve({
          power_mode: "auto",
          runtime_state: "sleeping",
          model_name: "Qwen2.5-1.5B-Instruct-Q4_K_M.gguf",
          model_size_mb: 1100,
          estimated_ram_mb: 0,
          last_boot_ms: null,
          model_exists: true,
        });
      }
      if (cmd === "set_llm_power_mode") {
        const mode = args?.mode ?? "off";
        return Promise.resolve({
          power_mode: mode,
          runtime_state: mode === "off" ? "off" : mode === "on" ? "ready" : "sleeping",
          model_name: "Qwen2.5-1.5B-Instruct-Q4_K_M.gguf",
          model_size_mb: 1100,
          estimated_ram_mb: mode === "on" ? 1420 : 0,
          last_boot_ms: 420,
          model_exists: true,
        });
      }
      if (cmd === "set_selected_avatar") {
        return Promise.resolve({ selected_avatar: args?.avatarId });
      }
      if (cmd === "execute_web_search") {
        return Promise.resolve(["https://duckduckgo.com/?q=rust&kp=1"]);
      }
      if (cmd === "get_telemetry") {
        return Promise.resolve({
          total_memory_mb: 16384,
          used_memory_mb: 8192,
          available_memory_mb: 8192,
          ram_usage_percent: 50,
          cpu_usage_percent: 23.6,
          cpu_cores_percent: [40.2, 7.1],
          os_name: "Darwin",
          top_processes: [{ pid: 7, name: "Chrome", memory_mb: 900 }],
        });
      }
      if (cmd === "list_running_apps") {
        return Promise.resolve(["Safari", "Terminal"]);
      }
      if (cmd === "get_weather") {
        return Promise.resolve({
          location: "Campinas",
          temp_c: 27.4,
          feels_like_c: 29.1,
          humidity: 58,
          wind_kph: 11.5,
          condition: "Parcialmente nublado",
          last_updated: "2026-12-26 14:30",
        });
      }
      if (cmd === "send_message") {
        return Promise.resolve({
          text: "Oi! Tudo certo por aqui.",
          intent: "conversational_llm",
          mood: "smile",
          latency_ms: 120,
          llm_status: {
            power_mode: "auto",
            runtime_state: "ready",
            model_name: "Qwen2.5-1.5B-Instruct-Q4_K_M.gguf",
            model_size_mb: 1100,
            estimated_ram_mb: 1400,
            last_boot_ms: 300,
            model_exists: true,
          },
          prompt_search_engines: null,
          pending_terminal_command: null,
          mermaid: null,
          files: { opened: [], modified: [], consumed: [] },
        });
      }
      if (cmd === "get_logs_snapshot") {
        return Promise.resolve({
          interactions: ["[2026-12-07] INTENT=system_telemetry"],
          errors: [],
          interactions_path: "/tmp/interactions.txt",
          errors_path: "/tmp/errors.txt",
        });
      }
      return Promise.resolve({});
    });
  });

  it("starts as the avatar alone (3x larger), without the square panel", () => {
    render(<App />);
    const floating = screen.getByRole("button", { name: "Abrir assistente" });
    const img = floating.querySelector("svg, img");
    expect(img).toHaveAttribute("width", "192");
    expect(img).toHaveAttribute("height", "192");
    expect(document.querySelector(".widget-shell")).toBeNull();
    expect(screen.queryByRole("button", { name: "Avatares" })).toBeNull();
    expect(document.documentElement.dataset.widgetMode).toBe("avatar");
  });

  it("has a close button on the avatar that does not open the quick box", () => {
    render(<App />);
    fireEvent.click(screen.getByRole("button", { name: "Fechar assistente" }));
    expect(screen.queryByTestId("quick-box")).toBeNull();
    expect(document.documentElement.dataset.widgetMode).toBe("avatar");
  });

  it("opens a small text box with mem/cpu/ar buttons when the avatar is clicked", async () => {
    render(<App />);
    const box = await openQuickBox();
    expect(screen.getByRole("textbox", { name: "Mensagem para o assistente" })).toHaveFocus();
    // Abaixo do campo: botões só com ícone; o nome vem na dica ao parar o mouse em cima.
    const filters = within(screen.getByRole("group", { name: "Filtros" })).getAllByRole("button");
    expect(filters.map((b) => b.getAttribute("data-tip"))).toEqual([
      "Memória",
      "CPU",
      "Aplicativos em execução",
      "Clima",
    ]);
    for (const b of filters) {
      expect(b.textContent).toBe("");
      expect(b.querySelector("svg")).not.toBeNull();
    }
    expect(document.querySelector(".widget-shell")).toBeNull();
    expect(document.documentElement.dataset.widgetMode).toBe("quick");

    // Novo clique no avatar fecha a caixa.
    fireEvent.click(screen.getByRole("button", { name: "Fechar caixa rápida" }));
    expect(box).not.toBeInTheDocument();
    expect(document.documentElement.dataset.widgetMode).toBe("avatar");
  });

  it("mem, cpu and ar answer right in the quick box", async () => {
    render(<App />);
    await openQuickBox();

    const filter = (name: string) => screen.getByRole("button", { name });
    const resultOf = async (title: string) => {
      const region = await screen.findByRole("region", { name: title });
      return {
        rows: within(region)
          .queryAllByRole("listitem")
          .map((li) => li.textContent),
        total: within(region).getByTestId("quick-result-total").textContent,
      };
    };

    fireEvent.click(filter("Memória"));
    expect(await resultOf("Memória RAM")).toEqual({
      rows: ["Em uso8,0 GB50%", "Livre8,0 GB50%"],
      total: "Total16,0 GB",
    });
    expect(filter("Memória")).toHaveAttribute("aria-pressed", "true");

    fireEvent.click(filter("CPU"));
    expect(await resultOf("CPU · 2 núcleos")).toEqual({
      rows: ["Núcleo 140%", "Núcleo 27%"],
      total: "Uso total24%",
    });

    // Cada botão também vai para o log do dia.
    expect(mockInvoke).toHaveBeenCalledWith("log_quick_action", {
      action: "mem",
      prompt: "botão mem",
      result: expect.stringContaining("Total: 16,0 GB"),
    });

    // Cada app em uma linha, com o totalizador.
    fireEvent.click(filter("Aplicativos em execução"));
    expect(await resultOf("Apps em execução")).toEqual({
      rows: ["Safari", "Terminal"],
      total: "Total2 apps",
    });
    expect(mockInvoke).toHaveBeenCalledWith("list_running_apps");
    expect(filter("Aplicativos em execução")).toHaveAttribute("aria-pressed", "true");
    expect(filter("Memória")).toHaveAttribute("aria-pressed", "false");

    // Clima: temperatura e condição na caixa rápida, e vai para o log do dia.
    fireEvent.click(filter("Clima"));
    expect(await resultOf("Clima · Campinas")).toEqual({
      rows: ["Temperatura27,4°CParcialmente nublado", "Sensação térmica29,1°C", "Umidade58%", "Vento12 km/h"],
      total: "Atualizado às14:30",
    });
    expect(mockInvoke).toHaveBeenCalledWith("get_weather");
    expect(mockInvoke).toHaveBeenCalledWith("log_quick_action", {
      action: "clima",
      prompt: "botão clima",
      result: expect.stringContaining("Temperatura: 27,4°C"),
    });
  });

  it("clicking mem, cpu or ar a second time closes its result", async () => {
    render(<App />);
    await openQuickBox();

    const names = [
      ["Memória", "Memória RAM"],
      ["CPU", "CPU · 2 núcleos"],
      ["Aplicativos em execução", "Apps em execução"],
    ] as const;
    for (const [button, title] of names) {
      const filter = screen.getByRole("button", { name: button });
      fireEvent.click(filter);
      expect(await screen.findByRole("region", { name: title })).toBeInTheDocument();
      expect(filter).toHaveAttribute("aria-pressed", "true");

      fireEvent.click(filter);
      await waitFor(() => expect(screen.queryByRole("region", { name: title })).toBeNull());
      expect(filter).toHaveAttribute("aria-pressed", "false");
    }

    // Fechado o resultado, um novo clique abre de novo.
    fireEvent.click(screen.getByRole("button", { name: "Memória" }));
    expect(await screen.findByRole("region", { name: "Memória RAM" })).toBeInTheDocument();
  });

  it("sends what is typed in the quick box and shows the reply", async () => {
    render(<App />);
    await openQuickBox();
    const field = screen.getByRole("textbox", { name: "Mensagem para o assistente" });
    fireEvent.change(field, { target: { value: "oi" } });
    fireEvent.submit(field.closest("form")!);

    expect(await screen.findByText("Oi! Tudo certo por aqui.")).toBeInTheDocument();
    expect(mockInvoke).toHaveBeenCalledWith("send_message", { message: "oi" });
    expect(field).toHaveValue("");
  });

  it("expands to the full panel and collapses back to the avatar", async () => {
    render(<App />);
    await openPanel();
    expect(document.querySelector(".widget-shell")).not.toBeNull();
    expect(document.documentElement.dataset.widgetMode).toBe("panel");

    fireEvent.click(screen.getByTitle("Recolher para o avatar"));
    expect(document.querySelector(".widget-shell")).toBeNull();
    expect(screen.getByRole("button", { name: "Abrir assistente" })).toBeInTheDocument();
  });

  it("does not open the quick box when the avatar is dragged", async () => {
    render(<App />);
    const floating = screen.getByRole("button", { name: "Abrir assistente" });
    fireEvent.pointerDown(floating, { button: 0, pointerId: 1, screenX: 100, screenY: 100 });
    fireEvent.pointerMove(floating, { pointerId: 1, screenX: 140, screenY: 120 });
    fireEvent.pointerUp(floating, { pointerId: 1, screenX: 140, screenY: 120 });
    fireEvent.click(floating);
    await Promise.resolve();
    expect(screen.queryByTestId("quick-box")).toBeNull();

    fireEvent.click(floating);
    expect(await screen.findByTestId("quick-box")).toBeInTheDocument();
  });

  it("shows today's log as datetime - action - prompt - result in the Logs tab", async () => {
    const line = "2026-12-08 11:54:03 - ação: Abrir aplicativo/arquivo - prompt: abra a calculadora - resultado: Abrindo Calculadora.";
    const base = mockInvoke.getMockImplementation()!;
    mockInvoke.mockImplementation((cmd: string, args?: Record<string, unknown>) =>
      cmd === "get_logs_snapshot"
        ? Promise.resolve({
            daily: [line],
            daily_path: "/tmp/logs/daily/2026-12-08.txt",
            interactions: [],
            errors: [],
            interactions_path: "/tmp/interactions.txt",
            errors_path: "/tmp/errors.txt",
          })
        : base(cmd, args)
    );
    render(<App />);
    await openPanel();
    fireEvent.click(screen.getByRole("button", { name: "Logs (.txt)" }));
    expect(await within(await screen.findByTestId("daily-log")).findByText(line)).toBeInTheDocument();
    expect(screen.getByText("/tmp/logs/daily/2026-12-08.txt")).toBeInTheDocument();
  });

  it("first run: the quick box offers to download the local AI and starts it", async () => {
    const base = mockInvoke.getMockImplementation()!;
    mockInvoke.mockImplementation((cmd: string, args?: Record<string, unknown>) =>
      cmd === "get_model_install_status"
        ? Promise.resolve({
            installed: false,
            llm_installed: false,
            stt_installed: false,
            size_bytes: 1_117_320_736,
            models: ["Qwen2.5-1.5B-Instruct", "NVIDIA Parakeet TDT 0.6B v3"],
            progress: null,
          })
        : base(cmd, args)
    );
    render(<App />);
    await openQuickBox();
    fireEvent.click(await screen.findByRole("button", { name: /Baixar \(1,0 GB\)/ }));
    expect(mockInvoke).toHaveBeenCalledWith("install_model");
    expect(await screen.findByText("Baixando a IA local · 0%")).toBeInTheDocument();
    // O avatar mostra o andamento mesmo com a caixa fechada.
    expect(screen.getByText("IA 0%")).toBeInTheDocument();
  });

  it("toggles LLM power mode between Auto, Ligada and Desligada", async () => {
    render(<App />);
    await openPanel();
    const offBtn = await screen.findByRole("button", { name: "Desligada" });
    fireEvent.click(offBtn);
    await waitFor(() => {
      expect(mockInvoke).toHaveBeenCalledWith("set_llm_power_mode", { mode: "off" });
      expect(screen.getByText(/Desligada \(0 MB\)/i)).toBeInTheDocument();
    });
  });

  it("allows selecting avatar from catalog and testing all 6 mood reactions", async () => {
    render(<App />);
    await openPanel();
    fireEvent.click(screen.getByRole("button", { name: "Avatares" }));
    const kitsuneBtn = await screen.findByText("Kitsune");
    fireEvent.click(kitsuneBtn);
    await waitFor(() => {
      expect(mockInvoke).toHaveBeenCalledWith("set_selected_avatar", { avatarId: "kitsune" });
    });

    for (const mood of ["smile", "cry", "angry", "nauseous", "flu", "migraine"]) {
      fireEvent.click(screen.getByRole("button", { name: mood }));
    }
    const stage = screen.getAllByTestId("avatar-stage")[0];
    expect(stage).toHaveAttribute("data-mood", "migraine");
  });

  it("switches the assistant skin to the Blender-rendered Zéfiro", async () => {
    render(<App />);
    await openPanel();
    fireEvent.click(screen.getByRole("button", { name: "Avatares" }));
    fireEvent.click(await screen.findByText("Zéfiro"));
    await waitFor(() => {
      expect(mockInvoke).toHaveBeenCalledWith("set_selected_avatar", { avatarId: "zefiro" });
    });

    fireEvent.click(screen.getByRole("button", { name: "angry" }));
    const hero = screen.getAllByTestId("avatar-stage")[1];
    expect(hero).toHaveAttribute("data-avatar", "zefiro");
    expect(hero).toHaveAttribute("data-kind", "sprite");
    expect(hero.querySelector("img")?.getAttribute("src")).toMatch(/angry\.webp/);
  });

  it("prompts user for search engines when requesting web search", async () => {
    render(<App />);
    await openPanel();
    fireEvent.click(screen.getByRole("button", { name: /Pesquisar Web/i }));
    expect(await screen.findByText(/Qual mecanismo de busca deseja usar/i)).toBeInTheDocument();

    const googleCheckbox = screen.getByLabelText(/Google \(SafeSearch\)/i);
    fireEvent.click(googleCheckbox);
    fireEvent.click(screen.getByRole("button", { name: "Pesquisar Agora" }));

    await waitFor(() => {
      expect(mockInvoke).toHaveBeenCalledWith("execute_web_search", {
        query: "inteligencia artificial",
        engines: ["duckduckgo", "google"],
      });
    });
  });

  it("Config tab: toggle picks cidade cadastrada or IP, saves the city and validates it", async () => {
    const base = mockInvoke.getMockImplementation()!;
    mockInvoke.mockImplementation((cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "set_weather_location") {
        if (args?.mode === "cadastro" && !String(args?.city ?? "").trim()) {
          return Promise.reject("Digite o nome da cidade para usar a localização cadastrada.");
        }
        return Promise.resolve({
          selected_avatar: "smartbot",
          llm_power_mode: "auto",
          always_on_top: false,
          browser_bridge_port: 47891,
          browser_bridge_token: "",
          weather_location_mode: args?.mode,
          weather_city: args?.city,
        });
      }
      return base(cmd, args);
    });

    render(<App />);
    await openPanel();
    fireEvent.click(screen.getByRole("button", { name: "Config" }));
    const toggle = await screen.findByTestId("weather-mode-switch");
    expect(toggle).toHaveAttribute("aria-checked", "false");

    // Ligar sem cidade: erro, toggle continua desligado.
    fireEvent.click(toggle);
    expect(await screen.findByTestId("weather-status")).toHaveTextContent(/Digite o nome da cidade/);
    expect(screen.getByTestId("weather-mode-switch")).toHaveAttribute("aria-checked", "false");

    // Digita a cidade e salva.
    fireEvent.change(screen.getByTestId("weather-city-input"), { target: { value: "  Campinas " } });
    fireEvent.click(screen.getByRole("button", { name: "Salvar" }));
    await waitFor(() =>
      expect(mockInvoke).toHaveBeenCalledWith("set_weather_location", { mode: "ip", city: "Campinas" })
    );

    fireEvent.click(screen.getByTestId("weather-mode-switch"));
    await waitFor(() =>
      expect(mockInvoke).toHaveBeenCalledWith("set_weather_location", { mode: "cadastro", city: "Campinas" })
    );
    expect(await screen.findByTestId("weather-status")).toHaveTextContent("Clima por cidade cadastrada: Campinas.");
    expect(screen.getByTestId("weather-mode-switch")).toHaveAttribute("aria-checked", "true");
  });

  it("allows switching between Performance and Quality profiles in the Config tab", async () => {
    const base = mockInvoke.getMockImplementation()!;
    mockInvoke.mockImplementation((cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "get_hardware_profile") {
        return Promise.resolve({
          total_ram_mb: 4096,
          available_ram_mb: 1800,
          cpu_cores: 2,
          is_low_spec: true,
          configured_profile: "auto",
          effective_profile: "performance",
          tuning: {
            llm_ctx: 1024,
            llm_batch: 128,
            llm_ubatch: 128,
            llm_gpu_layers: 0,
            llm_no_warmup: true,
            llm_idle_shutdown_secs: 8,
            min_free_ram_mb: 420,
            render_antialias: false,
            render_max_dpr: 1.0,
            render_use_pmrem: false,
            render_focused_fps: 18,
            render_background_fps: 5,
          },
        });
      }
      if (cmd === "set_performance_profile") {
        return Promise.resolve({
          total_ram_mb: 4096,
          available_ram_mb: 1800,
          cpu_cores: 2,
          is_low_spec: true,
          configured_profile: args?.profile,
          effective_profile: args?.profile,
          tuning: {
            llm_ctx: args?.profile === "quality" ? 4096 : 1024,
            llm_batch: args?.profile === "quality" ? 512 : 128,
            llm_ubatch: args?.profile === "quality" ? 512 : 128,
            llm_gpu_layers: args?.profile === "quality" ? 99 : 0,
            llm_no_warmup: args?.profile !== "quality",
            llm_idle_shutdown_secs: args?.profile === "quality" ? 45 : 8,
            min_free_ram_mb: 420,
            render_antialias: args?.profile === "quality",
            render_max_dpr: args?.profile === "quality" ? 2.0 : 1.0,
            render_use_pmrem: args?.profile === "quality",
            render_focused_fps: args?.profile === "quality" ? 60 : 18,
            render_background_fps: args?.profile === "quality" ? 15 : 5,
          },
        });
      }
      return base(cmd, args);
    });

    render(<App />);
    await openPanel();
    fireEvent.click(screen.getByRole("button", { name: "Config" }));
    expect(await screen.findByTestId("settings-panel")).toBeInTheDocument();
    expect(screen.getByText(/Modo Leve Recomendado/i)).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("profile-opt-quality"));
    await waitFor(() => {
      expect(mockInvoke).toHaveBeenCalledWith("set_performance_profile", { profile: "quality" });
      expect(screen.getByText(/60 \/ 15 FPS/i)).toBeInTheDocument();
    });
  });
});
