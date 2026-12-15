/**
 * Insert citation (⌘⇧K): the bibliography's keys, written at the caret with
 * the citation command Settings › Editor chose (`citation-command.ts`). Tab
 * and Shift+Tab, or a press on a command under the list, switch the command
 * for this one citation; the next opening starts on the chosen one again.
 */
import { useReducer } from "react";
import { useLingui } from "@lingui/react/macro";
import { SearchPickerDialog, type SearchPickerItem } from "../components/ui/search-picker-dialog";
import { renderKeycaps } from "../components/ui/render-keycaps";
import { CITATION_KEY, citationChoices, citationLabel, citeWith, useCitationCommand } from "../editor/latex/citation-command";
import "./citation-picker.css";

type CitationPickerProps = {
  items: SearchPickerItem[];
  onClose: () => void;
  /** Write `citation` at the caret. */
  onInsert: (citation: string) => void;
};

/** Tab or Shift+Tab steps round `count` choices; a press picks one. */
type CitationPickerAction = { type: "step"; by: 1 | -1; count: number } | { type: "pick"; index: number };

function citationAt(at: number, action: CitationPickerAction) {
  if (action.type === "pick") return action.index;
  // Settings can drop the writer's own template while the picker is open.
  return (Math.min(at, action.count - 1) + action.by + action.count) % action.count;
}

export function CitationPicker({ open, ...props }: CitationPickerProps & { open: boolean }) {
  // Mounted only while open, so each opening starts on the chosen command.
  return open ? <CitationPickerForm {...props} /> : null;
}

function CitationPickerForm({ items, onClose, onInsert }: CitationPickerProps) {
  const { t } = useLingui();
  const [choice] = useCitationCommand();
  const { choices, start } = citationChoices(choice);
  const [at, dispatch] = useReducer(citationAt, start);
  // Settings can drop the writer's own template while the picker is open.
  const current = choices[Math.min(at, choices.length - 1)];
  const command = citationLabel(current.template);
  return (
    <SearchPickerDialog
      open
      title={t`Insert citation`}
      placeholder={t`Insert ${command}`}
      items={items}
      onClose={onClose}
      onSelect={(item) => onInsert(citeWith(current.template, item.label))}
      onKeyDown={(event) => {
        if (event.key !== "Tab" || event.altKey || event.ctrlKey || event.metaKey) return;
        event.preventDefault();
        // The dialog's focus trap moves focus on Tab; here Tab is the picker's.
        event.stopPropagation();
        dispatch({ type: "step", by: event.shiftKey ? -1 : 1, count: choices.length });
      }}
      footer={(
        <div className="command-palette-footer quick-open-footer citation-picker-footer">
          <span aria-hidden="true">{renderKeycaps(["⇥"])}{t`Switch command`}</span>
          <div className="citation-picker-commands" role="radiogroup" aria-label={t`Citation command`}>
            {choices.map((entry, index) => (
              <button
                key={entry.command}
                type="button"
                role="radio"
                // Tab switches the command, so the commands are no Tab stops.
                tabIndex={-1}
                aria-checked={entry === current}
                title={citationLabel(entry.template)}
                className="citation-picker-command"
                // Focus stays in the field, which holds the query.
                onMouseDown={(event) => event.preventDefault()}
                onClick={() => dispatch({ type: "pick", index })}
              >
                {entry.command === "custom" ? t`Custom` : entry.template.split(CITATION_KEY).join("")}
              </button>
            ))}
          </div>
        </div>
      )}
    />
  );
}
