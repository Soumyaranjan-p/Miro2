import { formatBytes } from "../../app/format";
import { useModel } from "../../app/model";
import type { ShelfItem } from "../../ipc/types";
import { Button } from "../../stageshow-kit/controls/Button";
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

function tileMeta(item: ShelfItem): string {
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
 * switches here and lights the drop target; dropped paths land as tiles.
 * Click a tile to open it, right-click to reveal it in Explorer, the x
 * removes one, Clear all empties the shelf. A file that moved away stays as
 * a dimmed tile ("Missing") until removed, so the shelf never silently
 * forgets something. Drag-out to other apps needs a native drag source the
 * webview does not expose; open/reveal cover that trip for now.
 */
export function ShelfPage() {
  const { snapshot, removeShelfItem, clearShelf, openShelfItem, dragActive } =
    useModel();
  const items = snapshot.shelf;

  if (items.length === 0) {
    return (
      <div className="page shelf-page">
        <div className="shelf-empty" data-active={dragActive || undefined}>
          <span className="shelf-empty-icon" aria-hidden="true">
            <ShelfIcon />
          </span>
          <p className="t-body shelf-empty-title">Drop files here</p>
          <p className="t-meta shelf-empty-hint">
            Files, folders and images wait on the shelf.
          </p>
        </div>
      </div>
    );
  }

  return (
    <div className="page shelf-page">
      <div className="shelf-toolbar">
        <span className="t-meta shelf-count tnum">
          {items.length} item{items.length === 1 ? "" : "s"}
        </span>
        {dragActive ? (
          <span className="t-label shelf-drop">Drop to add</span>
        ) : null}
        <Button
          size="small"
          variant="ghost"
          className="shelf-clear"
          onClick={clearShelf}
        >
          Clear all
        </Button>
      </div>

      <ul className="shelf-grid">
        {items.map((item) => (
          <li
            key={item.id}
            className="shelf-tile"
            data-missing={item.exists ? undefined : "true"}
          >
            <button
              type="button"
              className="shelf-tile-open"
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
              <span className="shelf-tile-icon" aria-hidden="true">
                <TileIcon item={item} />
              </span>
              <span className="shelf-tile-text">
                <span className="shelf-tile-name">{item.name}</span>
                <span className="t-meta shelf-tile-meta tnum">
                  {item.note && (item.kind === "link" || item.kind === "text")
                    ? item.note
                    : tileMeta(item)}
                </span>
              </span>
            </button>
            <button
              type="button"
              className="shelf-tile-remove"
              aria-label={`Remove ${item.name} from the shelf`}
              onClick={() => removeShelfItem(item.id)}
            >
              <CloseIcon width={10} height={10} />
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}
