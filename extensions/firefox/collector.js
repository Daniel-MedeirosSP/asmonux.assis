// Shared DOM collector & Top-10 extractor for Chrome, Edge, Firefox and Safari extensions.
(function () {
  function extractRankedItems() {
    const items = [];
    document.querySelectorAll("ol li").forEach((li) => {
      const txt = (li.innerText || li.textContent || "").trim().replace(/\s+/g, " ");
      if (txt.length >= 2 && items.length < 10 && !items.includes(txt)) {
        items.push(txt);
      }
    });
    if (items.length === 0) {
      document.querySelectorAll("table tr").forEach((tr, idx) => {
        if (idx === 0) return;
        const cells = Array.from(tr.querySelectorAll("td,th"))
          .slice(0, 3)
          .map((c) => (c.innerText || c.textContent || "").trim().replace(/\s+/g, " "))
          .filter(Boolean);
        const line = cells.join(" - ");
        if (line.length >= 2 && items.length < 10 && !items.includes(line)) {
          items.push(line);
        }
      });
    }
    return items;
  }

  globalThis.__ASMONUX_ASSIS_COLLECT_PAGE__ = function () {
    return {
      url: window.location.href,
      title: document.title || "Sem titulo",
      html: document.documentElement ? document.documentElement.outerHTML.slice(0, 500000) : "",
      ranked_items: extractRankedItems(),
    };
  };
})();
