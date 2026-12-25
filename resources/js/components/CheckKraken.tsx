import { router } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { useAction } from '../action';
import Icon from './Icon';

/** Asks a person to check real orders on Kraken itself, and to say when they have. */
export default function CheckKraken({ canChange, children }: { canChange: boolean; children: ReactNode }) {
    const { busy, problem, options } = useAction();

    return (
        <section className="problem check-kraken" aria-label="Check this on Kraken">
            <Icon shape="problem" />
            <div>
                {children}
                {problem && <p role="alert">{problem}</p>}
                <p className="actions">
                    <a className="button" href="https://pro.kraken.com/" target="_blank" rel="noreferrer">
                        <Icon shape="out" />
                        Open Kraken
                    </a>
                    {canChange && (
                        <button
                            className="plain"
                            disabled={busy}
                            onClick={() => router.put('/automatic-trading', {}, options)}
                        >
                            <Icon shape="yes" />
                            {busy ? 'Saving…' : "I've checked"}
                        </button>
                    )}
                </p>
            </div>
        </section>
    );
}
