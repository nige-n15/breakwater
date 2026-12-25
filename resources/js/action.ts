import { useState } from 'react';

/** What to pass to Inertia's router so a change that didn't work always says so. */
export function useAction() {
    const [busy, setBusy] = useState(false);
    const [errors, setErrors] = useState<Record<string, string>>({});
    const fail = (problem: string) => {
        setErrors({ '': problem });
        return false;
    };
    const options = {
        preserveScroll: true,
        onStart: () => {
            setBusy(true);
            setErrors({});
        },
        onFinish: () => setBusy(false),
        onError: setErrors,
        onHttpException: () => fail('Something went wrong. Please try again in a few minutes.'),
        onNetworkError: () => fail("The website can't be reached. Refresh the page to see whether it worked."),
    };

    return { busy, errors, problem: Object.values(errors)[0], options, clear: () => setErrors({}) };
}
