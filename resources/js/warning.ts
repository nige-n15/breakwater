import { useState } from 'react';

/** The server said that some settings lost money on past prices. They are saved only if the person presses again. */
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

    return {
        /** Why to think again about these settings, or null if there is no warning about them. */
        warned: warning?.about === about ? warning.why : null,
        note: (errors: Record<string, string>) => setWarning((before) => warningAfter(before, errors, about)),
    };
}
