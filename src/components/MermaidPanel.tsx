import React, { useEffect, useRef, useState } from "react";
import type { MermaidOutput } from "../types";

interface MermaidPanelProps {
  output: MermaidOutput;
  onExport: (format: "mmd" | "md" | "svg" | "png", svgContent?: string) => void;
}

// O mermaid é pesado: só é carregado (import dinâmico) quando há um diagrama para desenhar.
let mermaidPromise: Promise<typeof import("mermaid").default> | null = null;
const loadMermaid = () => {
  mermaidPromise ??= import("mermaid").then(({ default: mermaid }) => {
    mermaid.initialize({ startOnLoad: false, theme: "dark", securityLevel: "strict" });
    return mermaid;
  });
  return mermaidPromise;
};

export const MermaidPanel: React.FC<MermaidPanelProps> = ({ output, onExport }) => {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const [svgMarkup, setSvgMarkup] = useState<string>("");
  const [showSource, setShowSource] = useState(false);

  useEffect(() => {
    let active = true;
    const renderDiagram = async () => {
      try {
        const id = `asmonux-assis-mmd-${Date.now()}`;
        const mermaid = await loadMermaid();
        const { svg } = await mermaid.render(id, output.mermaid_code);
        if (active) {
          setSvgMarkup(svg);
          if (containerRef.current) {
            containerRef.current.innerHTML = svg;
          }
        }
      } catch {
        if (active && containerRef.current) {
          containerRef.current.textContent = output.mermaid_code;
        }
      }
    };
    renderDiagram();
    return () => {
      active = false;
    };
  }, [output.mermaid_code]);

  return (
    <div className="mermaid-panel" data-testid="mermaid-panel">
      <div className="mermaid-header">
        <strong>{output.title}</strong>
        <span className="pill">{output.used_llm ? "LLM + Validador" : "Estruturador Rápido"}</span>
      </div>

      <div ref={containerRef} className="mermaid-canvas" />

      {showSource && <pre className="mermaid-code">{output.mermaid_code}</pre>}

      <div className="mermaid-actions">
        <button type="button" onClick={() => setShowSource((v) => !v)}>
          {showSource ? "Ocultar Código" : "Ver Código"}
        </button>
        <button type="button" onClick={() => onExport("mmd")}>
          Salvar .mmd
        </button>
        <button type="button" onClick={() => onExport("md")}>
          Salvar .md
        </button>
        <button type="button" disabled={!svgMarkup} onClick={() => onExport("svg", svgMarkup)}>
          Salvar .svg
        </button>
      </div>
    </div>
  );
};
