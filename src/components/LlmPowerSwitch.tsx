import React from "react";
import type { LlmPowerMode, LlmStatusSnapshot } from "../types";

interface LlmPowerSwitchProps {
  status: LlmStatusSnapshot;
  onChangeMode: (mode: LlmPowerMode) => void;
}

const STATE_TEXT: Record<LlmStatusSnapshot["runtime_state"], string> = {
  off: "Desligada (0 MB)",
  sleeping: "Auto: Dormindo (0 MB)",
  starting: "Ligando LLM...",
  ready: "Pronta",
  generating: "Gerando...",
  missing_model: "Modelo ausente",
};

export const LlmPowerSwitch: React.FC<LlmPowerSwitchProps> = ({ status, onChangeMode }) => {
  return (
    <div className="llm-power-box" data-testid="llm-power-switch">
      <div className="llm-power-seg" role="group" aria-label="Chave Liga/Desliga da LLM Local">
        {(["auto", "on", "off"] as LlmPowerMode[]).map((mode) => (
          <button
            key={mode}
            type="button"
            className={`seg-btn ${status.power_mode === mode ? "active" : ""}`}
            onClick={() => onChangeMode(mode)}
          >
            {mode === "auto" ? "Auto" : mode === "on" ? "Ligada" : "Desligada"}
          </button>
        ))}
      </div>
      <div className="llm-meta">
        <span className={`dot state-${status.runtime_state}`} />
        <span>
          {STATE_TEXT[status.runtime_state]}
          {status.estimated_ram_mb > 0 ? ` (~${status.estimated_ram_mb} MB)` : ""}
        </span>
      </div>
    </div>
  );
};
