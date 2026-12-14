import { useEffect, useReducer, useRef } from "react";
import { useLingui } from "@lingui/react/macro";
import { invoke } from "@tauri-apps/api/core";
import { SettingsGroup, SettingsRow } from "../components/ui/settings-row";
import { SegmentedControl } from "../components/ui/segmented-control";
import { CheckboxField } from "../components/ui/checkbox-field";
import {
  defaultCitationFormat,
  keepableFields,
  parseCitationFormat,
  type CitationFormat,
  type FieldPreset,
  type NameOrder,
} from "../papers/citation-format";

/**
 * How a paper is written into a `.bib`: which optional fields stay, and the
 * order of author names. It applies to the entry being written only; the
 * "Format .bib" command is what reformats a whole file.
 */
export function CitationFormatSettings() {
  const { t } = useLingui();
  const [{ format, loaded }, update] = useReducer(
    (state: { format: CitationFormat; loaded: boolean }, patch: Partial<{ format: CitationFormat; loaded: boolean }>) => ({ ...state, ...patch }),
    { format: defaultCitationFormat, loaded: false },
  );
  const setFormat = (value: CitationFormat) => update({ format: value });
  const active = useRef(true);

  useEffect(() => {
    active.current = true;
    invoke<unknown>("get_citation_format")
      .then((value) => { if (active.current) setFormat(parseCitationFormat(value)); })
      .catch(() => {})
      .finally(() => { if (active.current) update({ loaded: true }); });
    return () => { active.current = false; };
  }, []);

  function change(next: CitationFormat) {
    const before = format;
    setFormat(next);
    // A failed save puts the page back: what it shows is what is written.
    invoke("set_citation_format", { format: next }).catch(() => { if (active.current) setFormat(before); });
  }

  const fieldNames: Record<string, string> = {
    volume: t`Volume`, number: t`Issue number`, pages: t`Pages`, doi: t`DOI`, url: t`URL`,
    arxiv: t`arXiv id`, publisher: t`Publisher`, editor: t`Editor`, series: t`Series`,
    address: t`Address`, month: t`Month`, note: t`Note`,
  };
  const presets: { value: FieldPreset; label: string; hint: string }[] = [
    { value: "full", label: t`Everything`, hint: t`Keeps every field the source gives.` },
    { value: "common", label: t`Common`, hint: t`Keeps volume, issue, pages and DOI. Drops the URL and arXiv fields.` },
    { value: "minimal", label: t`Minimal`, hint: t`Keeps authors, title, year and venue only.` },
    { value: "custom", label: t`Custom`, hint: t`Keeps the fields you tick.` },
  ];
  const hint = presets.find((preset) => preset.value === format.preset)?.hint;

  return (
    <SettingsGroup title={t`BibTeX entries`} data-setting="literature-citation-format">
      <SettingsRow
        label={t`Fields to keep`}
        description={<>{hint} {t`Applies to an entry when it is written. A preprint always keeps its arXiv id.`}</>}
      >
        <SegmentedControl
          ariaLabel={t`Fields to keep`}
          value={format.preset}
          items={presets.map(({ value, label }) => ({ value, label }))}
          onChange={(preset) => change({ ...format, preset })}
        />
      </SettingsRow>
      {format.preset === "custom" && (
        <div className="citation-format-fields">
          {keepableFields.map((field) => (
            <CheckboxField
              key={field}
              label={fieldNames[field]}
              disabled={!loaded}
              checked={format.customFields.includes(field)}
              onChange={(event) => change({
                ...format,
                customFields: event.target.checked
                  ? [...format.customFields, field]
                  : format.customFields.filter((kept) => kept !== field),
              })}
            />
          ))}
        </div>
      )}
      <SettingsRow label={t`Author names`} description={t`Written as “Last, First” or “First Last”. An entry’s key is never changed.`}>
        <SegmentedControl
          ariaLabel={t`Author names`}
          value={format.nameOrder}
          items={[
            { value: "last-first", label: t`Last, First` },
            { value: "first-last", label: t`First Last` },
            { value: "as-written", label: t`As given` },
          ] satisfies { value: NameOrder; label: string }[]}
          onChange={(nameOrder) => change({ ...format, nameOrder })}
        />
      </SettingsRow>
    </SettingsGroup>
  );
}
