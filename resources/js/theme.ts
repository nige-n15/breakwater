import { useSyncExternalStore } from 'react';

export type Theme = 'light' | 'dark';

/** Kept on the device rather than the account, because a phone and a laptop often differ. */
const KEY = 'theme';

/** What this device was told to use, or null to match its own setting. */
export function chosenTheme(): Theme | null {
    try {
        const chosen = localStorage.getItem(KEY);
        return chosen === 'light' || chosen === 'dark' ? chosen : null;
    } catch {
        return null;
    }
}

const device = () => window.matchMedia('(prefers-color-scheme: dark)');

function show(chosen: Theme | null) {
    document.documentElement.dataset.theme = chosen ?? (device().matches ? 'dark' : 'light');
}

export function chooseTheme(chosen: Theme | null) {
    try {
        if (chosen) {
            localStorage.setItem(KEY, chosen);
        } else {
            localStorage.removeItem(KEY);
        }
    } catch {
        // Some private windows keep nothing, so it lasts until the page is closed.
    }
    show(chosen);
}

/** app.html sets the first one, before anything is drawn. This keeps up with the device after that. */
export function followTheme() {
    const update = () => show(chosenTheme());
    update();
    device().addEventListener('change', update);
    window.addEventListener('storage', update);
}

function watch(changed: () => void) {
    const watcher = new MutationObserver(changed);
    watcher.observe(document.documentElement, { attributeFilter: ['data-theme'] });
    return () => watcher.disconnect();
}

/** The one on screen now, for what a stylesheet can't reach. */
export function useTheme(): Theme {
    return useSyncExternalStore(
        watch,
        () => (document.documentElement.dataset.theme === 'dark' ? 'dark' : 'light'),
        () => 'light',
    );
}
