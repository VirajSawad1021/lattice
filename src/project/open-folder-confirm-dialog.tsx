import { useId } from "react";
import { useLingui } from "@lingui/react/macro";
import { FolderOpen } from "lucide-react";
import type { PendingOpenConfirmation } from "../app-types";
import { Button } from "../components/ui/button";
import { buttonClassName } from "../components/ui/button-styles";
import { ModalDialog } from "../components/ui/modal-dialog";
import { MotionButton } from "../components/ui/motion";

export type OpenFolderConfirmChoice = "open" | "choose" | "cancel";

export type OpenFolderConfirmRequest = {
  pending: PendingOpenConfirmation;
  answer: (choice: OpenFolderConfirmChoice) => void;
};

function folderDisplayName(path: string): string {
  const trimmed = path.replace(/[\\/]+$/, "");
  const parts = trimmed.split(/[\\/]/).filter(Boolean);
  return parts.at(-1) || path;
}

/**
 * Confirmation shown when double-clicking a loose `.tex` file whose resolved
 * project root is a shared or system folder (Home, Desktop, Downloads,
 * Documents, drive root, or Temp). Opening it creates `.research/` and
 * `.gitignore` entries there, so Lattice asks before touching the folder.
 */
export default function OpenFolderConfirmDialog({ request }: { request: OpenFolderConfirmRequest }) {
  const { t } = useLingui();
  const descriptionId = useId();
  const { pending, answer } = request;
  const folderName = folderDisplayName(pending.projectRoot);
  const isTemp = pending.kind === "temp";
  const title = isTemp
    ? t`Open this file from a temporary folder?`
    : t`Open “${folderName}” as a Lattice project?`;
  const description = isTemp
    ? t`This file is inside a temporary folder (${pending.projectRoot}). Changes saved here may be cleared by the system, and opening it will create a hidden .research folder and .gitignore entries there.`
    : t`Opening “${folderName}” (${pending.projectRoot}) as a project will create a hidden .research folder and .gitignore entries in this shared folder.`;

  return (
    <ModalDialog label={title} describedBy={descriptionId} onClose={() => answer("cancel")}>
      <div className="modal import-conflict-modal">
        <div className="modal-icon" data-tone="warning" aria-hidden="true"><FolderOpen size={18} /></div>
        <h2>{title}</h2>
        <p id={descriptionId}>{description}</p>
        <div className="modal-actions">
          <Button variant="ghost" onClick={() => answer("cancel")}>{t`Cancel`}</Button>
          <Button variant="secondary" onClick={() => answer("choose")}>{t`Choose another folder`}</Button>
          <MotionButton autoFocus className={buttonClassName({ variant: "primary" })} onClick={() => answer("open")}>
            {t`Open this folder`}
          </MotionButton>
        </div>
      </div>
    </ModalDialog>
  );
}
