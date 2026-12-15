import { useReducer } from "react";
import { useLingui } from "@lingui/react/macro";
import { Check, CircleAlert, Code2, Loader2 } from "lucide-react";
import { Popover, PopoverContent, PopoverTrigger } from "../components/ui/popover";
import { usePythonHelpStatus } from "../editor/python/use-python-help";
import type { PythonHelp, PythonHelpSnapshot } from "../editor/python/python-help";

/**
 * The status bar's Python item: the environment the code help reads packages
 * from, and the way to choose another. When the help cannot run it says so
 * here instead: the tools that run it are missing (Install), or it stopped
 * (Retry).
 */
export function PythonStatus(props: {
  projectRoot: string;
  enabled: boolean;
  onMissingPaperTools?: (failure: string) => void;
}) {
  const status = usePythonHelpStatus(props.projectRoot, props.enabled);
  if (!status) return null;
  return <PythonStatusItem help={status.help} snapshot={status.snapshot} onMissingPaperTools={props.onMissingPaperTools} />;
}

function PythonStatusItem({ help, snapshot, onMissingPaperTools }: {
  help: PythonHelp;
  snapshot: PythonHelpSnapshot;
  onMissingPaperTools?: (failure: string) => void;
}) {
  const { t } = useLingui();
  const [open, setOpen] = useReducer((_: boolean, next: boolean) => next, false);
  const { phase, current, envs, message } = snapshot;
  const busy = phase === "starting" || phase === "restarting";
  const label = phase === "missing" ? t`Python tools missing`
    : phase === "failed" ? t`Python help stopped`
    : current?.label ?? (busy ? t`Starting Python help` : t`Python`);
  const icon = busy ? <Loader2 size={12} className="status-python-spin" aria-hidden="true" />
    : phase === "missing" || phase === "failed" ? <CircleAlert size={12} aria-hidden="true" />
    : <Code2 size={12} aria-hidden="true" />;
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <button
          type="button"
          className="status-item status-python"
          data-phase={phase}
          title={phase === "ready" ? t`Python environment: choose another` : message || label}
          aria-label={t`Python environment: ${label}`}
        >
          {icon}
          <span className="status-python-label">{label}</span>
        </button>
      </PopoverTrigger>
      <PopoverContent side="top" align="end" sideOffset={6} className="word-count-popover status-more-popover" aria-label={t`Python environment`}>
        {(phase === "missing" || phase === "failed") && (
          <div className="status-python-problem">
            <p>{phase === "missing" ? t`Python code help needs Lattice's paper tools, which are not installed.` : t`The Python language server stopped.`}</p>
            {phase === "failed" && message && <p className="word-count-note">{message}</p>}
            <button
              type="button"
              className="status-more-row"
              onClick={() => {
                setOpen(false);
                if (phase === "missing" && onMissingPaperTools) onMissingPaperTools(message);
                else void help.retry();
              }}
            >
              <span>{phase === "missing" && onMissingPaperTools ? t`Install` : t`Try again`}</span>
            </button>
          </div>
        )}
        {envs.length > 0 ? (
          <div className="status-more-rows" role="menu">
            {envs.map((env) => (
              <button
                key={env.python}
                type="button"
                role="menuitemradio"
                aria-checked={env.python === current?.python}
                className="status-more-row"
                title={env.python}
                onClick={() => {
                  setOpen(false);
                  if (env.python !== current?.python) void help.choose(env.python);
                }}
              >
                {env.python === current?.python ? <Check size={14} aria-hidden="true" /> : <span className="status-python-blank" aria-hidden="true" />}
                <span>{env.label}</span>
              </button>
            ))}
          </div>
        ) : (
          <p className="word-count-note">{t`No Python environment found. Code help reads the standard library only.`}</p>
        )}
      </PopoverContent>
    </Popover>
  );
}
