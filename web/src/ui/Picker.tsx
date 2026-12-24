// A list to choose from, with a search field on top. Arrows move, Enter picks, and Esc closes.

import { type KeyboardEvent, type ReactNode, useEffect, useId, useRef, useState } from 'react';
import { Icon } from './Icon';
import { ui } from './parts';

export interface Option {
  readonly id: string;
  readonly name: string;
  readonly sub?: string | undefined;
  /** The `d` of an icon. */
  readonly icon?: string | undefined;
  /** Something short at the end, such as "3 steps". */
  readonly end?: ReactNode;
}

interface Props {
  readonly label: string;
  readonly placeholder: string;
  readonly text: string;
  readonly onText: (text: string) => void;
  readonly options: readonly Option[];
  readonly onPick: (option: Option) => void;
  readonly onClose?: (() => void) | undefined;
  /** What is shown above and below the options. */
  readonly heading?: ReactNode;
  readonly note?: ReactNode;
  readonly autoFocus?: boolean;
  /** Shows the options even when nothing was typed. */
  readonly open: boolean;
  readonly columns?: 1 | 2;
  readonly field?: string | undefined;
  readonly iconSize?: number;
  /** Whether the options belong to the text. Enter waits until they do, so it never picks something for an older text. */
  readonly ready?: boolean;
  /** Shows a button in the field that does the same as Enter. */
  readonly submit?: { readonly label: string; readonly className: string } | undefined;
  readonly children?: ReactNode;
}

export const Picker = (props: Props) => {
  const {
    label,
    placeholder,
    text,
    onText,
    options,
    onPick,
    onClose,
    heading,
    note,
    autoFocus,
    open,
    columns = 1,
    field,
    iconSize = 20,
    ready = true,
    submit,
    children,
  } = props;
  const [at, setAt] = useState(0);
  /** Enter was pressed before the options were there. */
  const [waiting, setWaiting] = useState(false);
  const id = useId();
  const input = useRef<HTMLInputElement>(null);
  const place = Math.min(at, Math.max(0, options.length - 1));
  useEffect(() => {
    if (autoFocus) input.current?.focus();
  }, [autoFocus]);
  // biome-ignore lint/correctness/useExhaustiveDependencies: other words mean other options, so start from the first one
  useEffect(() => {
    setAt(0);
    setWaiting(false);
  }, [text]);
  useEffect(() => {
    if (open) document.getElementById(`${id}-${place}`)?.scrollIntoView({ block: 'nearest' });
  }, [id, place, open]);

  const enter = () => {
    const option = options[place];
    if (!ready) setWaiting(true);
    else if (option) onPick(option);
  };
  // biome-ignore lint/correctness/useExhaustiveDependencies: this happens once, when the options have arrived
  useEffect(() => {
    if (waiting && ready) {
      setWaiting(false);
      enter();
    }
  }, [waiting, ready]);

  const onKey = (event: KeyboardEvent) => {
    if (event.key === 'Escape') {
      if (!open && !onClose) return;
      event.preventDefault();
      event.stopPropagation();
      if (onClose) onClose();
      else onText('');
    } else if (event.key === 'Enter' && open) {
      event.preventDefault();
      enter();
    } else if ((event.key === 'ArrowDown' || event.key === 'ArrowUp') && open) {
      event.preventDefault();
      setAt(Math.max(0, Math.min(options.length - 1, place + (event.key === 'ArrowDown' ? 1 : -1))));
    }
  };

  return (
    <>
      <div className={field ?? ui.search}>
        <Icon name="search" size={iconSize} />
        <input
          ref={input}
          type="search"
          role="combobox"
          autoComplete="off"
          spellCheck={false}
          aria-label={label}
          aria-expanded={open}
          aria-controls={`${id}-list`}
          aria-autocomplete="list"
          aria-activedescendant={open && options.length > 0 ? `${id}-${place}` : undefined}
          placeholder={placeholder}
          value={text}
          onChange={(event) => onText(event.target.value)}
          onKeyDown={onKey}
        />
        {children}
        {submit && (
          <button type="button" className={submit.className} onClick={enter}>
            {submit.label}
          </button>
        )}
      </div>
      {open && (
        <div>
          {heading}
          <div
            id={`${id}-list`}
            role="listbox"
            aria-label={label}
            style={{
              display: 'grid',
              gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))`,
              gap: '2px 20px',
              margin: '0 -10px',
            }}
          >
            {options.map((option, i) => (
              <button
                key={option.id}
                id={`${id}-${i}`}
                type="button"
                role="option"
                aria-selected={i === place}
                tabIndex={-1}
                className={ui.row}
                // The option disappears once it is picked. The focus stays in the field, for the next one.
                onMouseDown={(event) => event.preventDefault()}
                onClick={() => onPick(option)}
              >
                {option.icon && (
                  <Icon path={option.icon} size={24} weight={1.75} colour="var(--picker-icon, var(--yellow))" />
                )}
                <span className={ui.grow}>
                  <span className={ui.name}>{option.name}</span>
                  {option.sub && <span className={ui.sub}>{option.sub}</span>}
                </span>
                {option.end}
              </button>
            ))}
          </div>
          {note}
        </div>
      )}
    </>
  );
};
