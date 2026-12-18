// Boîtes de dialogue propres à GitKrakit : configuration Git Flow et
// préférences (agents ACP).

import { api, errorText } from "./api.js";
import { el, modal } from "./dom.js";

/** Choix des branches principale et de développement ; résout [main, develop] ou null. */
export function gitflowDialog({ main, develop, branches, initialized }) {
  return modal({
    title: initialized ? "Configurer Git Flow" : "Initialiser Git Flow",
    width: 400,
    build(body) {
      const listId = "gitflow-branches";
      const datalist = el("datalist", { id: listId }, branches.map((b) => el("option", { value: b })));
      const field = (label, value) => {
        const input = el("input", { type: "text", value, list: listId, spellcheck: "false", "aria-label": label });
        body.append(el("label", { class: "field" }, el("span", { text: label }), input));
        return input;
      };
      const mainInput = field("Branche principale", main);
      const developInput = field("Branche de développement", develop);
      body.append(datalist);
      return { mainInput, developInput };
    },
    buttons(close, { mainInput, developInput }) {
      let ok;
      const values = () => [mainInput.value.trim(), developInput.value.trim()];
      const update = () => {
        const [m, d] = values();
        ok.disabled = !(m && d && m !== d);
      };
      mainInput.addEventListener("input", update);
      developInput.addEventListener("input", update);
      queueMicrotask(update);
      return [
        { label: "Annuler", onClick: () => close(null) },
        {
          label: initialized ? "Enregistrer" : "Initialiser",
          primary: true,
          ref: (node) => (ok = node),
          onClick: () => close(values()),
        },
      ];
    },
  });
}

/**
 * Préférences : un interrupteur par agent ACP, appliqué et enregistré
 * immédiatement. `onChange(enabledIds)` est appelé à chaque bascule.
 */
export function preferencesDialog({ providers, enabled, onChange }) {
  return modal({
    title: "Préférences",
    width: 460,
    build(body) {
      body.append(el("h3", { class: "dialog-subtitle", text: "Agents ACP" }));
      const switches = new Map();
      const warning = el("p", {
        class: "warning",
        text: "Aucun agent activé : le bouton « Générer via ACP » reste indisponible.",
        hidden: enabled.length > 0,
      });
      const save = async () => {
        const ids = [...switches].filter(([, input]) => input.checked).map(([id]) => id);
        try {
          const saved = await api.setAcpEnabled(ids);
          warning.hidden = saved.length > 0;
          onChange(saved);
        } catch (error) {
          warning.hidden = false;
          warning.textContent = errorText(error);
        }
      };
      for (const provider of providers) {
        const input = el("input", { type: "checkbox", role: "switch", "aria-label": `Activer l'agent ${provider.label}` });
        input.checked = enabled.includes(provider.id);
        input.addEventListener("change", save);
        switches.set(provider.id, input);
        body.append(
          el(
            "label",
            { class: "pref-row", title: `Proposer ${provider.label} pour la génération de message de commit` },
            el("span", { class: "pref-text" }, el("strong", { text: provider.label }), el("span", { class: "mono muted", text: provider.package })),
            el("span", { class: "switch" }, input, el("span", { class: "switch-track" })),
          ),
        );
      }
      body.append(warning);
    },
    buttons: (close) => [{ label: "Fermer", primary: true, onClick: () => close(true) }],
  });
}
