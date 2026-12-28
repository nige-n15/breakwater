import { useEffect, useId, useRef, type ReactNode } from 'react';

import Icon, { type Shape } from './Icon';

/** A window over the page. Escape and its buttons close it. */
export default function Window({
    icon,
    title,
    wide = false,
    done = false,
    onClose,
    children,
}: {
    icon: Shape;
    title: string;
    wide?: boolean;
    /** Whether it only changes the form behind it, which is saved there. */
    done?: boolean;
    onClose: () => void;
    children: ReactNode;
}) {
    const dialog = useRef<HTMLDialogElement>(null);
    const name = useId();
    useEffect(() => dialog.current?.showModal(), []);
    const close = () => dialog.current?.close();

    return (
        <dialog
            ref={dialog}
            className={wide ? 'window wide' : 'window'}
            aria-labelledby={name}
            onClose={(event) => {
                // React also passes on the closing of a window opened from inside this one.
                if (event.target === event.currentTarget) {
                    onClose();
                }
            }}
            onKeyDown={(event) => {
                // Enter would save the form behind it, out of sight.
                if (done && event.key === 'Enter' && event.target instanceof HTMLInputElement) {
                    event.preventDefault();
                    close();
                }
            }}
        >
            <header className="actions">
                <h2 id={name}>
                    <Icon shape={icon} />
                    {title}
                </h2>
                <button type="button" className="plain" onClick={close}>
                    <Icon shape="no" />
                    Close
                </button>
            </header>
            {children}
            {done && (
                <footer className="actions">
                    <button type="button" className="button" onClick={close}>
                        <Icon shape="yes" />
                        Done
                    </button>
                    <p className="note">This only fills in the form. Nothing is saved yet.</p>
                </footer>
            )}
        </dialog>
    );
}
