(function () {
  const api = typeof browser !== "undefined" ? browser : chrome;
  const tokenInput = document.getElementById("token");
  const statusEl = document.getElementById("status");
  const sendBtn = document.getElementById("send");

  api.storage?.local?.get(["asmonuxAssisToken"], (res) => {
    if (res && res.asmonuxAssisToken) {
      tokenInput.value = res.asmonuxAssisToken;
    }
  });

  sendBtn.addEventListener("click", async () => {
    const token = tokenInput.value.trim();
    if (!token) {
      statusEl.textContent = "Informe o token de ~/.asmonux.assis/config.json";
      return;
    }
    api.storage?.local?.set({ asmonuxAssisToken: token });

    api.tabs.query({ active: true, currentWindow: true }, async (tabs) => {
      const tab = tabs && tabs[0];
      if (!tab || !tab.id) {
        statusEl.textContent = "Nenhuma aba ativa encontrada.";
        return;
      }
      try {
        const results = await api.scripting.executeScript({
          target: { tabId: tab.id },
          func: () => (globalThis.__ASMONUX_ASSIS_COLLECT_PAGE__ ? globalThis.__ASMONUX_ASSIS_COLLECT_PAGE__() : null),
        });
        const payload = results && results[0] && results[0].result;
        if (!payload) {
          statusEl.textContent = "Não foi possível ler esta página.";
          return;
        }
        const resp = await fetch("http://127.0.0.1:47891/tab", {
          method: "POST",
          headers: {
            "Content-Type": "application/json",
            "X-Asmonux-Assis-Token": token,
          },
          body: JSON.stringify({
            browser: navigator.userAgent.includes("Edg/")
              ? "Edge"
              : navigator.userAgent.includes("Firefox")
              ? "Firefox"
              : navigator.userAgent.includes("Safari") && !navigator.userAgent.includes("Chrome")
              ? "Safari"
              : "Chrome",
            ...payload,
          }),
        });
        statusEl.textContent = resp.ok ? "Aba enviada ao Asmonux.Assis!" : `Erro HTTP ${resp.status}`;
      } catch (err) {
        statusEl.textContent = `Falha: ${err}`;
      }
    });
  });
})();
