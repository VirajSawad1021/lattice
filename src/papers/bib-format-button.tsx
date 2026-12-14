import { useReducer } from "react";
import { useLingui } from "@lingui/react/macro";
import { invoke } from "@tauri-apps/api/core";
import { WandSparkles } from "lucide-react";
import { toMessage } from "../app-utils";
import { showError, showNotice } from "../app/notify";
import { Button } from "../components/ui/button";
import { InfinityLoader } from "../components/ui/activity-icons";
import { InlineMessage } from "../components/ui/inline-message";
import { PanelHeader } from "../components/ui/panel-header";
import { SheetDialog } from "../components/ui/sheet-dialog";
import "./bib-format-button.css";

type FormatChange = { key: string; before: string; after: string };
type FormatPreview = { path: string; changes: FormatChange[]; unchanged: number; unavailable: string | null };

type SheetState = { preview: FormatPreview | null; busy: boolean; open: boolean };

/**
 * "Format .bib": lays every entry of this file out as the Literature setting
 * says, after showing which entries would change. Nothing is written until the
 * writer applies the preview, as one step the file's history can undo.
 */
export function BibFormatButton({ path, disabled }: { path: string; disabled?: boolean }) {
  const { t } = useLingui();
  const [{ preview, busy, open }, update] = useReducer(
    (state: SheetState, patch: Partial<SheetState>) => ({ ...state, ...patch }),
    { preview: null, busy: false, open: false },
  );
  const setPreview = (value: FormatPreview | null) => update({ preview: value });
  const setBusy = (value: boolean) => update({ busy: value });
  const setOpen = (value: boolean) => update({ open: value });

  async function show() {
    setBusy(true);
    try {
      setPreview(await invoke<FormatPreview>("preview_bibliography_format", { path }));
      update({ busy: false, open: true });
    } catch (error) {
      showError(toMessage(error));
      setBusy(false);
    }
  }

  async function apply() {
    if (!preview) return;
    setBusy(true);
    try {
      const count = await invoke<number>("apply_bibliography_format", { path, previewed: preview.changes });
      update({ busy: false, open: false });
      showNotice(t({ message: `Formatted ${{ count }} entries.` }));
    } catch (error) {
      showError(toMessage(error));
      setBusy(false);
    }
  }

  return (
    <>
      <Button size="compact" variant="secondary" disabled={disabled || busy} title={t`Format .bib`} onClick={() => void show()}>
        {busy ? <InfinityLoader size={13} /> : <WandSparkles size={13} aria-hidden="true" />}
        <span className="bib-visual-add-label">{t`Format .bib`}</span>
      </Button>
      {open && preview && (
        <SheetDialog className="bib-format-sheet" label={t`Format .bib`} dirty={preview.changes.length > 0} onClose={() => setOpen(false)}>
          <PanelHeader className="drawer-header" icon={<WandSparkles size={16} />} title={t`Format .bib`} onClose={() => setOpen(false)} />
          <div className="bib-format-body">
            {preview.unavailable
              ? <InlineMessage level="warning">{preview.unavailable}</InlineMessage>
              : preview.changes.length === 0
                ? <p>{t`Every entry already matches your setting.`}</p>
                : (
                  <>
                    <p>{t({ message: `${{ count: preview.changes.length }} entries would change. ${{ rest: preview.unchanged }} stay as they are. Keys never change.` })}</p>
                    <ul className="bib-format-changes">
                      {preview.changes.map((change) => (
                        <li key={change.key}>
                          <strong>{change.key}</strong>
                          <div className="bib-format-pair">
                            <pre aria-label={t`Before`}>{change.before}</pre>
                            <pre aria-label={t`After`}>{change.after}</pre>
                          </div>
                        </li>
                      ))}
                    </ul>
                  </>
                )}
            <div className="bib-format-actions">
              <Button variant="ghost" onClick={() => setOpen(false)}>{t`Cancel`}</Button>
              <Button disabled={busy || !!preview.unavailable || preview.changes.length === 0} onClick={() => void apply()}>{t`Apply`}</Button>
            </div>
          </div>
        </SheetDialog>
      )}
    </>
  );
}
