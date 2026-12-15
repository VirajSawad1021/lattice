/**
 * The file URIs a language server and the editor name documents by, and the
 * project-relative paths the app names them by. The server is given absolute
 * `file://` URIs; the app's paths are relative to the project folder, with
 * forward slashes on every platform.
 */

const WINDOWS_DRIVE = /^[A-Za-z]:\//;

/** An absolute path in forward slashes, a Windows drive letter under a leading slash. */
function asUriPath(absolute: string): string {
  const slashed = absolute.replace(/\\/g, "/");
  return slashed.startsWith("/") ? slashed : `/${slashed}`;
}

function encodeSegments(path: string): string {
  return path
    .split("/")
    .map((segment) => (/^[A-Za-z]:$/.test(segment) ? segment : encodeURIComponent(segment)))
    .join("/");
}

function joinPath(root: string, relative: string): string {
  const base = root.replace(/[\\/]+$/, "");
  return relative ? `${base}/${relative.replace(/^\/+/, "")}` : base;
}

/** The URI of `relative` (project-relative) inside `projectRoot`; the root's own URI when `relative` is empty. */
export function fileUri(projectRoot: string, relative = ""): string {
  return `file://${encodeSegments(asUriPath(joinPath(projectRoot, relative)))}`;
}

/** The absolute path (forward slashes, drive letter first on Windows) a `file://` URI names, or null for any other scheme. */
export function pathOfFileUri(uri: string): string | null {
  if (!uri.startsWith("file://")) return null;
  let path: string;
  try {
    path = decodeURIComponent(uri.slice("file://".length));
  } catch {
    return null;
  }
  return WINDOWS_DRIVE.test(path.slice(1)) ? path.slice(1) : path;
}

/**
 * Where a server's location is: `project` (project-relative) when the file is
 * inside the project folder, else `outside` (the absolute path), e.g. the
 * standard library or a package in a virtual environment.
 */
export type LocatedFile = { project: string } | { outside: string };

export function locateFile(projectRoot: string, uri: string): LocatedFile | null {
  const absolute = pathOfFileUri(uri);
  if (absolute === null) return null;
  const root = projectRoot.replace(/\\/g, "/").replace(/\/+$/, "");
  // A Windows path is the same file in any letter case; a POSIX one is not.
  const windows = WINDOWS_DRIVE.test(`${root}/`);
  const head = absolute.slice(0, root.length);
  const inside = windows ? head.toLowerCase() === root.toLowerCase() : head === root;
  if (inside && absolute.length > root.length && absolute[root.length] === "/") {
    return { project: absolute.slice(root.length + 1) };
  }
  return { outside: absolute };
}
