// Intent: the working-memory reading says what Activity Monitor would show for the same processes (their footprint),
// beside the resident size, which also counts pages a process freed that macOS has not taken back. The lines below
// are `footprint -p` output from the macos-15 runner at the working-memory moment; the expected sums are worked out
// by hand.
import { assert, test } from "vitest";
import { footprintKiB, totalFootprintMiB } from "./apps.mjs";

const line = (head, amount) => `======\n${head}: 64-bit    Footprint: ${amount} (16384 bytes per page)\n======\n`;

test("a footprint in MB or KB reads as KiB", () => {
  assert.strictEqual(footprintKiB(line("lattice-gpui [15930]", "110 MB")), 110 * 1024);
  assert.strictEqual(footprintKiB(line("com.apple.WebKit.Networking [20002]", "4097 KB")), 4097);
  assert.strictEqual(footprintKiB("footprint: no process with pid 15930"), null);
});

test("the native app's four processes add up to its footprint, and one unread process leaves the total unread", () => {
  const read = {
    15930: footprintKiB(line("lattice-gpui [15930]", "110 MB")),
    17480: footprintKiB(line("texlab [17480]", "68 MB")),
    20066: footprintKiB(line("com.apple.WebKit.WebContent [20066]", "40 MB")),
    20002: footprintKiB(line("com.apple.WebKit.Networking [20002]", "4097 KB")),
  };
  // 110 + 68 + 40 MiB, and 4097 KiB.
  assert.closeTo(totalFootprintMiB(read), 218 + 4097 / 1024, 1e-9);
  assert.strictEqual(totalFootprintMiB({ ...read, 20002: null }), null);
});
