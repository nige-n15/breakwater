import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';

import { chooseTheme, chosenTheme, followTheme } from '../../resources/js/theme';

let kept: Map<string, string>;
let page: { theme?: string };
let device: { matches: boolean; changed?: () => void };

beforeEach(() => {
    kept = new Map();
    page = {};
    device = { matches: false };
    vi.stubGlobal('document', { documentElement: { dataset: page } });
    vi.stubGlobal('window', {
        matchMedia: () => ({
            get matches() {
                return device.matches;
            },
            addEventListener: (_: string, changed: () => void) => (device.changed = changed),
        }),
        addEventListener: () => {},
    });
    vi.stubGlobal('localStorage', {
        getItem: (key: string) => kept.get(key) ?? null,
        setItem: (key: string, value: string) => kept.set(key, value),
        removeItem: (key: string) => kept.delete(key),
    });
});
afterEach(() => vi.unstubAllGlobals());

const sunset = () => {
    device.matches = true;
    device.changed?.();
};

describe('light and dark', () => {
    it('follow the device until someone chooses', () => {
        followTheme();
        expect(page.theme).toBe('light');
        sunset();
        expect(page.theme).toBe('dark');
    });

    it('stay as chosen when the device changes', () => {
        followTheme();
        chooseTheme('light');
        sunset();
        expect(page.theme).toBe('light');
        expect(chosenTheme()).toBe('light');
    });

    it('go back to matching the device', () => {
        chooseTheme('dark');
        chooseTheme(null);
        expect(page.theme).toBe('light');
        expect(chosenTheme()).toBeNull();
    });

    it('still change in a browser that keeps nothing', () => {
        const refuse = () => {
            throw new Error('Not allowed');
        };
        vi.stubGlobal('localStorage', { getItem: refuse, setItem: refuse, removeItem: refuse });
        chooseTheme('dark');
        expect(page.theme).toBe('dark');
        expect(chosenTheme()).toBeNull();
    });
});
