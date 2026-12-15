import { expect, it } from "vitest";
import { fileUri, locateFile, pathOfFileUri } from "./lsp-uri";

// Intent: the server is given absolute file URIs, the app names files by
// project-relative paths (LATT-644's classic part).

it("names a project file by an absolute URI with each folder name encoded", () => {
  expect(fileUri("/home/ana/my paper", "src/data prep.py")).toBe("file:///home/ana/my%20paper/src/data%20prep.py");
  expect(fileUri("/home/ana/paper/", "")).toBe("file:///home/ana/paper");
});

it("puts a Windows drive letter in the URI's path and reads it back without the leading slash", () => {
  const uri = fileUri("C:\\Users\\Ana\\paper", "src/a.py");
  expect(uri).toBe("file:///C:/Users/Ana/paper/src/a.py");
  expect(pathOfFileUri(uri)).toBe("C:/Users/Ana/paper/src/a.py");
});

it("finds a server's location inside the project as a project-relative path", () => {
  expect(locateFile("/home/ana/paper", "file:///home/ana/paper/src/a%20b.py")).toEqual({ project: "src/a b.py" });
  expect(locateFile("C:\\Users\\Ana\\paper", "file:///c:/users/ana/paper/main.py")).toEqual({ project: "main.py" });
});

it("calls a location in a sibling folder, the standard library or an environment outside the project", () => {
  expect(locateFile("/home/ana/paper", "file:///home/ana/paper-two/a.py")).toEqual({ outside: "/home/ana/paper-two/a.py" });
  expect(locateFile("/home/ana/paper", "file:///usr/lib/python3.12/os.py")).toEqual({ outside: "/usr/lib/python3.12/os.py" });
});

it("does not treat a POSIX path that differs by letter case as the project's", () => {
  expect(locateFile("/home/ana/Paper", "file:///home/ana/paper/a.py")).toEqual({ outside: "/home/ana/paper/a.py" });
});

it("has no path for another scheme", () => {
  expect(locateFile("/p", "untitled:Untitled-1")).toBeNull();
  expect(pathOfFileUri("https://example.com/a.py")).toBeNull();
});
