import { useEffect, useRef, useState, type KeyboardEvent } from "react";

import { useModel } from "../../app/model";
import { formatDue } from "../../app/format";
import { CheckIcon, CloseIcon, PlusIcon, TodoIcon } from "../../ui/icons";
import { TextField } from "../../ui/kit";

/**
 * To-do. A real input adds on Enter or the + button (empty is refused);
 * rows complete with the round check, delete with the x, and edit in place
 * on double-click. While any input is active the notch holds itself open and
 * focused — `notch_typing` keeps the Rust machine from walking it down
 * mid-sentence; blur releases.
 *
 * One shape: an add row at the top, then a list of 24px rows — the check
 * leading, the title, the due date at the right, and a delete key that
 * appears on the row you are on. Empty is a glyph and a sentence on the
 * island's own black, no dashed box.
 */
export function TodoPage() {
  const { snapshot, addTodo, toggleTodo, deleteTodo, renameTodo, setTyping } = useModel();
  const todo = snapshot.todo;
  const [draft, setDraft] = useState("");
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editDraft, setEditDraft] = useState("");
  const inputRef = useRef<HTMLInputElement>(null);
  const editRef = useRef<HTMLInputElement>(null);
  const rejected = useRef(false);

  const done = todo.filter((item) => item.done).length;
  const open = todo.length - done;

  const submit = () => {
    const clean = draft.trim();
    if (!clean) {
      rejected.current = true;
      inputRef.current?.classList.remove("miro-reject");
      void inputRef.current?.offsetWidth;
      inputRef.current?.classList.add("miro-reject");
      window.setTimeout(() => inputRef.current?.classList.remove("miro-reject"), 400);
      return;
    }
    addTodo(clean);
    setDraft("");
    inputRef.current?.focus();
  };

  const startEdit = (id: string, title: string) => {
    setEditingId(id);
    setEditDraft(title);
    requestAnimationFrame(() => editRef.current?.select());
  };

  const commitEdit = () => {
    if (editingId === null) return;
    const clean = editDraft.trim();
    if (clean) renameTodo(editingId, clean);
    setEditingId(null);
    setTyping(false, "todo-edit");
    editRef.current?.blur();
  };

  const onEditKey = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === "Escape") {
      setEditingId(null);
      setTyping(false, "todo-edit");
    }
  };

  const rows = [...todo].sort((a, b) => {
    if (a.done !== b.done) return a.done ? 1 : -1;
    return 0;
  });

  useEffect(
    () => () => {
      setTyping(false, "todo-unmount");
    },
    [setTyping],
  );

  return (
    <div className="page todo-page">
      <div className="todo-add">
        <TextField
          ref={inputRef}
          className="todo-add-field"
          aria-label="New task"
          placeholder="Add a task…"
          value={draft}
          onChange={(event) => setDraft(event.target.value)}
          onSubmitValue={submit}
          onFocus={() => setTyping(true, "todo-add")}
          onBlur={() => setTyping(false, "todo-add")}
        />
        <button
          type="button"
          className="todo-add-button"
          aria-label="Add task"
          onClick={submit}
          tabIndex={-1}
        >
          <PlusIcon />
        </button>
      </div>

      {todo.length === 0 ? (
        <div className="todo-empty">
          <TodoIcon size={20} className="todo-empty-icon" aria-hidden="true" />
          <p className="todo-empty-title">Nothing yet</p>
          <p className="todo-empty-hint">Type above and press Enter.</p>
        </div>
      ) : (
        <>
          <ul className="todo-list">
            {rows.slice(0, 8).map((item) => (
              <li
                key={item.id}
                className="todo-row"
                data-done={item.done ? "true" : undefined}
              >
                <button
                  type="button"
                  role="checkbox"
                  aria-checked={item.done}
                  aria-label={item.done ? `Reopen: ${item.title}` : `Complete: ${item.title}`}
                  className="todo-check"
                  onClick={() => toggleTodo(item.id)}
                >
                  {item.done ? <CheckIcon width={11} height={11} /> : null}
                </button>

                {editingId === item.id ? (
                  <TextField
                    ref={editRef}
                    className="todo-edit-field"
                    aria-label="Edit task"
                    value={editDraft}
                    autoFocus
                    onChange={(event) => setEditDraft(event.target.value)}
                    onSubmitValue={commitEdit}
                    onKeyDown={onEditKey}
                    onBlur={commitEdit}
                    onFocus={() => setTyping(true, "todo-edit")}
                  />
                ) : (
                  <span
                    className="todo-title"
                    onDoubleClick={() => startEdit(item.id, item.title)}
                    title="Double-click to edit"
                  >
                    {item.title}
                  </span>
                )}

                {item.dueAt !== null && editingId !== item.id ? (
                  <span className="todo-due">{formatDue(item.dueAt)}</span>
                ) : null}

                <button
                  type="button"
                  className="todo-delete"
                  aria-label={`Delete: ${item.title}`}
                  tabIndex={-1}
                  onClick={() => deleteTodo(item.id)}
                >
                  <CloseIcon width={11} height={11} />
                </button>
              </li>
            ))}
          </ul>

          <p className="todo-count">
            {open} open · {done} done
          </p>
        </>
      )}
    </div>
  );
}
