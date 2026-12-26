import React from "react";
import { AppWindow, Clock, Cpu, Maximize2, MemoryStick, Send, Thermometer, type LucideIcon } from "lucide-react";
import type { QuickResult } from "../utils/quickStats";

export type QuickAction = "mem" | "cpu" | "ar" | "clima";

const FILTERS: { id: QuickAction; name: string; Icon: LucideIcon }[] = [
  { id: "mem", name: "Memória", Icon: MemoryStick },
  { id: "cpu", name: "CPU", Icon: Cpu },
  { id: "ar", name: "Aplicativos em execução", Icon: AppWindow },
  { id: "clima", name: "Clima", Icon: Thermometer },
];

interface QuickBoxProps {
  /** Aviso/progresso do download da IA, mostrado acima do campo. */
  setup?: React.ReactNode;
  /** Contadores/alarmes ativos em tempo real. */
  timers?: React.ReactNode;
  /** Quantidade de alertas/alarmes ativos (exibe o ícone de relógio quando > 0). */
  timerCount?: number;
  timersOpen?: boolean;
  timerRinging?: boolean;
  timerLabel?: string;
  onToggleTimers?: () => void;
  /** Card de alarme tocando estilo Alexa (Parar / Soneca +5 min). */
  ringingBanner?: React.ReactNode;
  value: string;
  onChange: (value: string) => void;
  onSubmit: () => void;
  onAction: (action: QuickAction) => void;
  onExpand: () => void;
  onClose: () => void;
  /** Lista de um filtro ou texto livre (resposta do assistente, erro). */
  reply: QuickResult | string | null;
  active: QuickAction | null;
  busy: boolean;
}

/**
 * Caixa rápida ao lado do avatar: campo de texto e, abaixo, botões só com ícone.
 * O nome de cada botão aparece ao parar o mouse em cima (data-tip).
 */
export const QuickBox: React.FC<QuickBoxProps> = ({
  setup,
  timers,
  timerCount = 0,
  timersOpen = false,
  timerRinging = false,
  timerLabel = "Alarmes ativos",
  onToggleTimers,
  ringingBanner,
  value,
  onChange,
  onSubmit,
  onAction,
  onExpand,
  onClose,
  reply,
  active,
  busy,
}) => (
  <div
    className={`quick-box ${timerRinging ? "ringing" : ""}`}
    data-testid="quick-box"
    onKeyDown={(e) => {
      if (e.key === "Escape") onClose();
    }}
  >
    {setup}
    <form
      className="quick-box-input"
      onSubmit={(e) => {
        e.preventDefault();
        onSubmit();
      }}
    >
      <input
        type="text"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        placeholder="Pergunte ou peça algo..."
        aria-label="Mensagem para o assistente"
        autoFocus
      />
      <button
        type="submit"
        className="quick-box-send"
        disabled={busy || !value.trim()}
        aria-label="Enviar"
        data-tip="Enviar"
        data-tip-align="right"
      >
        <Send size={12} />
      </button>
    </form>

    <div className="quick-box-tools">
      <div className="quick-box-filters" role="group" aria-label="Filtros">
        {FILTERS.map(({ id, name, Icon }) => (
          <button
            key={id}
            type="button"
            className={`quick-box-icon ${active === id ? "active" : ""}`}
            aria-label={name}
            aria-pressed={active === id}
            data-tip={name}
            disabled={busy}
            onClick={() => onAction(id)}
          >
            <Icon size={13} aria-hidden="true" />
          </button>
        ))}
        {timerCount > 0 && (
          <button
            type="button"
            className={`quick-box-icon quick-box-clock ${timersOpen ? "active" : ""} ${timerRinging ? "ringing" : ""}`}
            aria-label={timerLabel}
            aria-pressed={timersOpen}
            data-tip={timerLabel}
            data-testid="quick-box-clock-btn"
            onClick={onToggleTimers}
          >
            <Clock size={13} aria-hidden="true" />
            {timerCount > 1 && <span className="quick-box-clock-count">{timerCount}</span>}
          </button>
        )}
      </div>
      <button
        type="button"
        className="quick-box-icon"
        aria-label="Abrir painel completo"
        data-tip="Abrir painel completo"
        data-tip-align="right"
        onClick={onExpand}
      >
        <Maximize2 size={12} aria-hidden="true" />
      </button>
    </div>

    {ringingBanner}

    {timers}

    {(busy || reply) && (
      <div className="quick-box-output" aria-live="polite">
        {busy ? (
          <p className="quick-box-reply busy">Pensando...</p>
        ) : typeof reply === "string" ? (
          <p className="quick-box-reply">{reply}</p>
        ) : (
          reply && <QuickResultList result={reply} />
        )}
      </div>
    )}
  </div>
);

/** Uma informação por linha, em uma única coluna, com o totalizador no rodapé. */
const QuickResultList: React.FC<{ result: QuickResult }> = ({ result }) => (
  <section className="quick-result" aria-label={result.title}>
    <header className="quick-result-title">{result.title}</header>
    {result.rows.length > 0 && (
      <ul className="quick-result-rows">
        {result.rows.map((row, i) => (
          <li key={`${row.label}-${i}`} className="quick-result-row" title={row.label}>
            <span className="quick-result-label">{row.label}</span>
            {row.value && (
              <span className="quick-result-value">
                {row.value}
                {row.detail && <small>{row.detail}</small>}
              </span>
            )}
          </li>
        ))}
      </ul>
    )}
    <footer className="quick-result-total" data-testid="quick-result-total">
      <span>{result.total.label}</span>
      <strong>{result.total.value}</strong>
    </footer>
  </section>
);
