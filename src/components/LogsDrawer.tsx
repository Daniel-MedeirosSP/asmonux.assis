import React from "react";
import type { LogsSnapshot } from "../types";

interface LogsDrawerProps {
  snapshot: LogsSnapshot | null;
  bridgeToken: string;
  bridgePort: number;
  onRefresh: () => void;
}

export const LogsDrawer: React.FC<LogsDrawerProps> = ({
  snapshot,
  bridgeToken,
  bridgePort,
  onRefresh,
}) => {
  return (
    <div className="logs-drawer" data-testid="logs-drawer">
      <div className="logs-header">
        <strong>Logs Paralelos (.txt) & Ponte</strong>
        <button type="button" onClick={onRefresh}>
          Atualizar
        </button>
      </div>

      <div className="bridge-info">
        <span>BrowserBridge: 127.0.0.1:{bridgePort}</span>
        <code>Token: {bridgeToken}</code>
      </div>

      <div className="log-block">
        <h4>Log do dia (data hora - ação - prompt - resultado)</h4>
        {snapshot?.daily_path && <small className="muted">{snapshot.daily_path}</small>}
        <div className="log-scroll" data-testid="daily-log">
          {snapshot?.daily?.length ? (
            snapshot.daily.map((line, i) => <div key={i} className="log-line">{line}</div>)
          ) : (
            <span className="muted">Nenhuma ação registrada hoje.</span>
          )}
        </div>
      </div>

      <div className="log-block">
        <h4>interactions.txt (Memória + Arquivos)</h4>
        <div className="log-scroll">
          {snapshot?.interactions.length ? (
            snapshot.interactions.map((line, i) => <div key={i} className="log-line">{line}</div>)
          ) : (
            <span className="muted">Sem interações registradas ainda.</span>
          )}
        </div>
      </div>

      <div className="log-block">
        <h4>errors.txt (Erros Paralelos Separados)</h4>
        <div className="log-scroll err">
          {snapshot?.errors.length ? (
            snapshot.errors.map((line, i) => <div key={i} className="log-line">{line}</div>)
          ) : (
            <span className="muted">Nenhum erro registrado.</span>
          )}
        </div>
      </div>
    </div>
  );
};
