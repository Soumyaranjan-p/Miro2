import {
  forwardRef,
  useState,
  type InputHTMLAttributes,
  type KeyboardEvent,
} from "react";

// The kit's Field skin — .ss-field, the inset ring, the focused accent ring —
// lives in the kit's own stylesheet; the demo Field component imports it, and
// this adapter (which mounts a real input instead of the demo's painted one)
// imports it here so the skin ships with the app.
import "../stageshow-kit/controls/Field.css";

/**
 * Adapters that put real, editable inputs inside the stageshow kit's field
 * skin. The kit's own Field is demo-driven (act.type() paints text), so the
 * app borrows its visual contract — the box, the inset ring, the focused
 * accent ring — around a native input that owns the keyboard, the caret and
 * the IME. Kit CSS stays authoritative; only the input itself is styled here.
 */

export interface TextFieldProps
  extends Omit<InputHTMLAttributes<HTMLInputElement>, "size"> {
  /** Pixels; the box tracks it so a short number field never fills the row. */
  width?: number;
  /** Called with the trimmed value on Enter. */
  onSubmitValue?: (value: string) => void;
  /** Enter was handled (e.g. submitted or rejected); block the default. */
  onEnter?: (value: string) => boolean;
}

export const TextField = forwardRef<HTMLInputElement, TextFieldProps>(
  function TextField(
    { width, onSubmitValue, onEnter, className, onBlur, onKeyDown, ...rest },
    ref,
  ) {
    const [focused, setFocused] = useState(false);

    const handleKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
      if (event.key === "Enter") {
        const raw = event.currentTarget.value;
        if (onSubmitValue) {
          event.preventDefault();
          onSubmitValue(raw.trim());
          return;
        }
        if (onEnter?.(raw.trim())) {
          event.preventDefault();
        }
      }
      onKeyDown?.(event);
    };

    return (
      <div className={`ss-field${className ? ` ${className}` : ""}`} data-focused={focused || undefined}>
        <div className="ss-field__box miro-field-box" style={width ? { width } : undefined}>
          <input
            {...rest}
            ref={ref}
            className="miro-field-input"
            data-focused={focused || undefined}
            onFocus={(event) => {
              setFocused(true);
              rest.onFocus?.(event);
            }}
            onBlur={(event) => {
              setFocused(false);
              onBlur?.(event);
            }}
            onKeyDown={handleKeyDown}
          />
        </div>
      </div>
    );
  },
);
