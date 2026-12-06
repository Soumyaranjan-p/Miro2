import { formatBytes } from "../../app/format";
import { useModel } from "../../app/model";
import type { ShelfItem } from "../../ipc/types";
import {
  CloseIcon,
  FileIcon,
  FolderIcon,
  LinkIcon,
  ShelfIcon,
  TextIcon,
} from "../../ui/icons";

function TileIcon({ item }: { item: ShelfItem }) {
  switch (item.kind) {
    case "dir":
      return <FolderIcon />;
    case "link":
      return <LinkIcon />;
    case "text":
      return <TextIcon />;
    default:
      return <FileIcon />;
  }
}

function rowMeta(item: ShelfItem): string {
  if (!item.exists) return "Missing";
  switch (item.kind) {
    case "dir":
      return "Folder";
    case "link":
      return "Link";
    case "text":
      return "Text";
    default:
      return formatBytes(item.sizeBytes);
  }
}

/**
 * Shelf — the notch's temporary holding area. A drag that enters the notch
 * switches here and the page takes its one accent ring; dropped paths land as
 * rows. Click a row to open it, right-click to reveal it in Explorer, the ×
 * removes one, Clear empties the shelf. A file that moved away keeps its row,
 * saying "Missing", so the shelf never silently forgets something. Drag-out to
 * other apps needs a native drag source the webview does not expose;
 * open/reveal cover that trip for now.
 *
 * Two shapes only: the empty page is a glyph and a sentence on the island's
 * own black (no dashed dropzone rectangle), and a filled shelf is one list of
 * 24px rows — the name leading, the size at the right, and a remove key that
 * appears on the row you are on instead of sitting on top of the filename.
 */
export function ShelfPage() {
  const { snapshot, removeShelfItem, clearShelf, openShelfItem, dragActive } =
    useModel();
  const items = snapshot.shelf;

  if (items.length === 0) {
    return (
      <div className="page shelf-page">
        <div className="shelf-empty" data-active={dragActive || undefined}>
          <ShelfIcon size={20} className="shelf-empty-icon" aria-hidden="true" />
          <p className="shelf-empty-title">
            {dragActive ? "Release to shelf" : "Drop files here"}
          </p>
          <p className="shelf-empty-hint">Files, folders, links and text</p>
        </div>
      </div>
    );
  }

  return (
    <div className="page shelf-page">
      <div className="shelf-bar">
        <span className="shelf-count" data-drop={dragActive || undefined}>
          {dragActive
            ? "Release to add"
            : `${items.length} item${items.length === 1 ? "" : "s"}`}
        </span>
        <button type="button" className="shelf-clear" onClick={clearShelf}>
          Clear
        </button>
      </div>

      <ul className="shelf-list">
        {items.map((item) => (
          <li
            key={item.id}
            className="shelf-row"
            data-missing={item.exists ? undefined : "true"}
          >
            <button
              type="button"
              className="shelf-open"
              title={item.path}
              aria-label={
                item.exists ? `Open ${item.name}` : `${item.name} is missing`
              }
              onClick={() => {
                if (item.exists) openShelfItem(item.path);
              }}
              onContextMenu={(event) => {
                event.preventDefault();
                if (item.exists) openShelfItem(item.path, true);
              }}
            >
              <span className="shelf-icon" aria-hidden="true">
                <TileIcon item={item} />
              </span>
              <span className="shelf-name">{item.name}</span>
              <span className="shelf-meta">
                {item.note && (item.kind === "link" || item.kind === "text")
                  ? item.note
                  : rowMeta(item)}
              </span>
            </button>
            <button
              type="button"
              className="shelf-remove"
              aria-label={`Remove ${item.name} from the shelf`}
              onClick={() => removeShelfItem(item.id)}
            >
              <CloseIcon size={11} />
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}
