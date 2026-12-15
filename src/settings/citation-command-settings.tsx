/**
 * Settings › Editor › Citation command, and the writer's own template under
 * it while Custom is chosen (`citation-command.ts`).
 */
import { useLingui } from "@lingui/react/macro";
import { Input } from "../components/ui/input";
import { InlineMessage } from "../components/ui/inline-message";
import { SettingsRow } from "../components/ui/settings-row";
import { SelectRow } from "./settings-controls";
import {
  BUILT_IN_CITATION_COMMANDS,
  CITATION_KEY,
  chooseCitationCommand,
  citationLabel,
  citationTemplate,
  type CitationCommand,
  useCitationCommand,
  usableCitationTemplate,
} from "../editor/latex/citation-command";

export function CitationCommandSettings() {
  const { t } = useLingui();
  const [choice, setChoice] = useCitationCommand();
  const options = {
    ...Object.fromEntries(BUILT_IN_CITATION_COMMANDS.map((command) => [command, citationLabel(citationTemplate(command))])),
    custom: t`Custom…`,
  } as Record<CitationCommand, string>;
  const placeholder = CITATION_KEY;
  const fallback = citationLabel(citationTemplate("cite"));
  const usable = usableCitationTemplate(choice.template);
  return (
    <>
      <SelectRow
        data-setting="citation-command"
        label={t`Citation command`}
        description={t`What Insert citation writes. Press Tab in its picker to switch for one citation.`}
        value={choice.command}
        options={options}
        onChange={(command) => setChoice((current) => chooseCitationCommand(current, command))}
      />
      {choice.command === "custom" && (
        <SettingsRow
          data-setting="citation-template"
          htmlFor="citation-template"
          label={t`Citation template`}
          description={usable ? t`Write ${placeholder} where the citation key goes.` : undefined}
        >
          <Input
            id="citation-template"
            controlSize="compact"
            spellCheck={false}
            autoComplete="off"
            placeholder="\autocite{key}"
            value={choice.template}
            onChange={(event) => {
              const template = event.target.value;
              setChoice((current) => ({ ...current, template }));
            }}
          />
        </SettingsRow>
      )}
      {/* After the row, not in its description: the message is a paragraph of its own. */}
      {choice.command === "custom" && !usable && (
        <InlineMessage level="warning">
          {t`Write ${placeholder} on one line where the citation key goes. Until then, Insert citation writes ${fallback}.`}
        </InlineMessage>
      )}
    </>
  );
}
