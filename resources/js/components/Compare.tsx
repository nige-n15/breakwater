import { useEffect, useId, useRef, useState } from 'react';

import Icon, { type Shape } from './Icon';

/** Two figures side by side, such as "2.2% < 10%". The server works out all of it. */
export interface Sum {
    icon: Shape;
    label: string;
    now: string;
    sign: '<' | '=' | '>';
    limit: string;
    /** Where both figures come from. */
    from: string;
}

const spoken = { '<': 'is less than', '=': 'is equal to', '>': 'is more than' };

/** Press it, or point at it, to see where its figures come from. */
export default function Compare({ sum: { icon, label, now, sign, limit, from }, ok }: { sum: Sum; ok?: boolean }) {
    const [pressed, setPressed] = useState(false);
    const [over, setOver] = useState(false);
    const box = useRef<HTMLDivElement>(null);
    const id = useId();
    const open = pressed || over;

    useEffect(() => {
        if (!open) {
            return;
        }
        const close = () => {
            setPressed(false);
            setOver(false);
        };
        // An iPhone doesn't move focus when something is tapped, so watching for blur isn't enough.
        const outside = (event: Event) => {
            if (!box.current?.contains(event.target as Node)) {
                close();
            }
        };
        const escape = (event: KeyboardEvent) => {
            if (event.key === 'Escape') {
                close();
            }
        };
        document.addEventListener('pointerdown', outside);
        document.addEventListener('focusin', outside);
        document.addEventListener('keydown', escape);
        return () => {
            document.removeEventListener('pointerdown', outside);
            document.removeEventListener('focusin', outside);
            document.removeEventListener('keydown', escape);
        };
    }, [open]);

    return (
        <div
            className="sum"
            ref={box}
            onPointerEnter={(event) => event.pointerType === 'mouse' && setOver(true)}
            onPointerLeave={() => setOver(false)}
        >
            <button type="button" aria-expanded={open} aria-controls={id} onClick={() => setPressed(!pressed)}>
                <Icon shape={icon} />
                <span className="what">{label}</span>
                <span className="figures">
                    {now} <span aria-hidden="true">{sign}</span>
                    <span className="sr-only"> {spoken[sign]} </span> {limit}
                </span>
                {ok !== undefined && (
                    <>
                        <Icon shape={ok ? 'yes' : 'no'} />
                        <span className="sr-only">{ok ? ', yes' : ', no'}</span>
                    </>
                )}
            </button>
            <p id={id} className="tip" role="status" hidden={!open}>
                {open && from}
            </p>
        </div>
    );
}
