// The editor's slide rail: each preview centered in its hover surface, its
// folio in the left gutter. Split out of server.mjs, which stages the runtime.

import { moduleFilePath, requireContract } from "./patch-contract.mjs";

export function transformOpenSlideThumbnailRail(source, id) {
  const modulePath = moduleFilePath(id);
  if (!modulePath.endsWith("/@open-slide/core/src/app/components/thumbnail-rail.tsx")) return null;
  const roomyGap = "group/thumb flex w-full items-start gap-2.5 rounded-[6px]";
  const trailingNumber = "mt-1.5 flex w-7 shrink-0 flex-col items-end gap-1";
  requireContract(source, [roomyGap, trailingNumber], "thumbnail rail layout");
  // Center the preview itself inside the hover surface and place the folio in
  // the resulting left gutter. Keeping both items in normal flex flow makes
  // the much wider preview look right-heavy even when their bounds are centered.
  return source
    .replace(
      roomyGap,
      "group/thumb relative flex w-full items-start justify-center gap-1 rounded-[6px] pl-2",
    )
    .replace(
      trailingNumber,
      "absolute left-2 mt-1.5 flex w-7 shrink-0 flex-col items-start gap-1",
    );
}
