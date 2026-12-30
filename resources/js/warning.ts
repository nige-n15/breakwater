import { useState } from 'react';

/** The server said that some settings lost money on past prices. They are used only if the person ticks a box. */
export interface Warning {
    /** The settings it is about. Any others have to be tried first. */
    about: string;
    why: string;
}

/** Only a newer warning replaces one. Another problem, such as a wrong code, must not make the person start again. */
export const warningAfter = (before: Warning | null, errors: Record<string, string>, about: string) =>
    errors.lost ? { about, why: errors.lost } : before;

export function useWarning(about: string) {
    const [warning, setWarning] = useState<Warning | null>(null);
    const [ticked, setTicked] = useState<string | null>(null);
    const warned = warning?.about === about ? warning.why : null;

    return {
        /** Why to think again about these settings, or null if there is no warning about them. */
        warned,
        /** Whether they ticked the box about these settings. It stays ticked until the settings change. */
        agreed: warned !== null && ticked === about,
        agree: (yes: boolean) => setTicked(yes ? about : null),
        note: (errors: Record<string, string>) => setWarning((before) => warningAfter(before, errors, about)),
    };
}
