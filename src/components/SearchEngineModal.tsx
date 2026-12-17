import React, { useState } from "react";

interface SearchEngineModalProps {
  query: string;
  onConfirm: (engines: string[]) => void;
  onCancel: () => void;
}

const ENGINES = [
  { id: "duckduckgo", label: "DuckDuckGo (SafeSearch)" },
  { id: "google", label: "Google (SafeSearch)" },
  { id: "bing", label: "Bing (SafeSearch)" },
  { id: "brave", label: "Brave Search (SafeSearch)" },
  { id: "startpage", label: "Startpage (Privado)" },
];

export const SearchEngineModal: React.FC<SearchEngineModalProps> = ({
  query,
  onConfirm,
  onCancel,
}) => {
  const [selected, setSelected] = useState<string[]>(["duckduckgo"]);

  const toggle = (id: string) => {
    setSelected((prev) =>
      prev.includes(id) ? prev.filter((item) => item !== id) : [...prev, id]
    );
  };

  return (
    <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Selecionar mecanismos de busca">
      <div className="modal-card">
        <h3>Qual mecanismo de busca deseja usar?</h3>
        <p className="muted">
          Pesquisa no navegador padrão com SafeSearch e filtro de segurança (Política B):
          <strong> &ldquo;{query}&rdquo;</strong>
        </p>
        <div className="engine-list">
          {ENGINES.map((eng) => (
            <label key={eng.id} className="engine-item">
              <input
                type="checkbox"
                checked={selected.includes(eng.id)}
                onChange={() => toggle(eng.id)}
              />
              <span>{eng.label}</span>
            </label>
          ))}
        </div>
        <div className="modal-actions">
          <button type="button" className="btn-secondary" onClick={onCancel}>
            Cancelar
          </button>
          <button
            type="button"
            className="btn-primary"
            disabled={selected.length === 0}
            onClick={() => onConfirm(selected)}
          >
            Pesquisar Agora
          </button>
        </div>
      </div>
    </div>
  );
};
