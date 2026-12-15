/**
 * Settings › Editor › Citation command: the citation Insert citation's
 * picker starts on, and the one a reference saved with Cite writes. The
 * picker can switch the command for one citation; only Settings changes the
 * one it starts on. Every window shares the choice. The native Mac app keeps
 * the same choice in `gpui/crates/lattice-settings/src/model/citation.rs`.
 */
import { changedFields, sharedSetting, useSharedSetting } from "../../settings/shared-setting";

/** What a citation template writes the key in place of, braces and all. */
// eslint-disable-next-line lingui/no-unlocalized-strings -- template syntax, the same in every language
export const CITATION_KEY = "{key}";

const CITATION_TEMPLATES = {
  cite: "\\cite{key}",
  parencite: "\\parencite{key}",
  textcite: "\\textcite{key}",
  citep: "\\citep{key}",
  citet: "\\citet{key}",
  // eslint-disable-next-line lingui/no-unlocalized-strings -- LaTeX written into the document
  "~cite": "~\\cite{key}",
} as const;

type BuiltInCitationCommand = keyof typeof CITATION_TEMPLATES;
export type CitationCommand = BuiltInCitationCommand | "custom";
/** The built-in commands, in the order Settings and the picker list them. */
export const BUILT_IN_CITATION_COMMANDS = Object.keys(CITATION_TEMPLATES) as BuiltInCitationCommand[];

/** The default command, and the writer's own template, kept while another command is the default. */
export type CitationChoice = { command: CitationCommand; template: string };

const DEFAULT_CITATION_CHOICE: CitationChoice = { command: "cite", template: "" };

export const citationTemplate = (command: BuiltInCitationCommand) => CITATION_TEMPLATES[command];

/** Whether `template` can write a citation: one line that says where the key goes. */
export const usableCitationTemplate = (template: string) => template.includes(CITATION_KEY) && !/[\r\n]/.test(template);

/**
 * The citation `template` writes for `key`: the key in braces wherever the
 * template says `{key}`. Split and joined, never `replace`, which would read
 * `$&` in a key or template as a pattern.
 */
export const citeWith = (template: string, key: string) => template.split(CITATION_KEY).join(`{${key}}`);

/** `template` as a placeholder or a menu shows it, `{…}` where the key goes. */
export const citationLabel = (template: string) => template.split(CITATION_KEY).join("{…}");

/** A stored choice, each field read on its own: one that is missing or unusable takes its default. */
function readCitationChoice(stored: unknown): CitationChoice {
  const record = stored && typeof stored === "object" ? stored as Record<string, unknown> : {};
  const commands: readonly unknown[] = [...BUILT_IN_CITATION_COMMANDS, "custom"];
  const command = commands.includes(record.command) ? record.command as CitationCommand : DEFAULT_CITATION_CHOICE.command;
  return { command, template: typeof record.template === "string" ? record.template : "" };
}

/**
 * The template the picker starts on: the chosen command's, or the writer's
 * own while it is usable, else `\cite`'s, so a half-written template never
 * writes a broken citation.
 */
export function defaultCitation(choice: CitationChoice): string {
  if (choice.command !== "custom") return CITATION_TEMPLATES[choice.command];
  return usableCitationTemplate(choice.template) ? choice.template : CITATION_TEMPLATES.cite;
}

/**
 * Every citation the picker offers, in order, and the one it starts on: the
 * built-in commands, then the writer's own template while it is usable, even
 * when another command is the default.
 */
export function citationChoices(choice: CitationChoice) {
  const choices: CitationChoice[] = BUILT_IN_CITATION_COMMANDS
    .map((command) => ({ command, template: CITATION_TEMPLATES[command] }));
  if (usableCitationTemplate(choice.template)) choices.push({ command: "custom", template: choice.template });
  return { choices, start: Math.max(0, choices.findIndex((entry) => entry.command === choice.command)) };
}

/**
 * `choice` with `command` the default. Choosing Custom before the writer has
 * a template of their own starts it from the citation in use, so the field
 * opens on one that works.
 */
export function chooseCitationCommand(choice: CitationChoice, command: CitationCommand): CitationChoice {
  const template = command === "custom" && !choice.template.trim() ? defaultCitation(choice) : choice.template;
  return { command, template };
}

export const CITATION_COMMAND_KEY = "lattice.citation-command.v1";

function loadCitationChoice(): CitationChoice {
  try {
    return readCitationChoice(JSON.parse(localStorage.getItem(CITATION_COMMAND_KEY) ?? "null"));
  } catch {
    return DEFAULT_CITATION_CHOICE;
  }
}

// Each field on its own: a template typed in one window never undoes the
// command another window just chose.
export const citationCommandSetting = sharedSetting(CITATION_COMMAND_KEY, loadCitationChoice, { merge: changedFields });

export const useCitationCommand = () => useSharedSetting(citationCommandSetting);

/** The citation the default command writes for `key`, as read now. */
export const defaultCitationFor = (key: string) => citeWith(defaultCitation(citationCommandSetting.get()), key);
