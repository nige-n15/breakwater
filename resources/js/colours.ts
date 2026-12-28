import type { CSSProperties } from 'react';

/** What everyone starts with. The coins stay apart for colour-blind readers. */
export const original = {
    main: '#3155b2',
    accent: '#3155b2',
    cash: '#0a6cff',
    bitcoin: '#ff6200',
    ethereum: '#6a11cb',
    other: '#5a6872',
};

export type Colours = typeof original;

/** `--raised` in app.css when it is dark, then light. Whatever shows up on these shows up on the rest. */
const DARK = '#362c62';
const LIGHT = '#e5edff';
/** The least contrast that is easy to read, and the least that makes a line or a dot easy to see. */
const READABLE = 4.5;
const VISIBLE = 3;

const channels = (hex: string) => [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16));

function brightness(hex: string) {
    const [red, green, blue] = channels(hex)
        .map((value) => value / 255)
        .map((value) => (value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4));
    return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
}

export function contrast(one: string, two: string) {
    const [light, dark] = [brightness(one), brightness(two)].sort((a, b) => b - a);
    return (light + 0.05) / (dark + 0.05);
}

/** White, or black where white would be hard to read. One of them always passes. */
export const textOn = (colour: string) => (contrast('#ffffff', colour) >= READABLE ? '#ffffff' : '#000000');

/** Mixes in black (0) or white (255), only as far as it takes to stand out from the surface. */
function shift(colour: string, towards: number, surface: string, enough: number) {
    let mixed = colour;
    for (let part = 0.05; contrast(mixed, surface) < enough; part += 0.05) {
        mixed = `#${channels(colour)
            .map((value) =>
                Math.round(value + (towards - value) * part)
                    .toString(16)
                    .padStart(2, '0'),
            )
            .join('')}`;
    }
    return mixed;
}

/** Light enough to read on a dark page, or dark enough to see or read on a light one. */
export const lighten = (colour: string) => shift(colour, 255, DARK, READABLE);
export const darken = (colour: string, enough = READABLE) => shift(colour, 0, LIGHT, enough);

/** Gives a page its colours. Anyone's choice stays readable, whatever they pick. */
export function palette(chosen: Colours | null = null) {
    const colours = { ...original, ...chosen };

    return {
        ...Object.fromEntries(
            Object.entries(colours).flatMap(([name, colour]) => [
                [`--${name}`, colour],
                [`--on-${name}`, textOn(colour)],
                // For lines and dots. app.css picks the one that suits the page, and calls it `--main-line` and so on.
                [`--${name}-on-dark`, lighten(colour)],
                [`--${name}-on-light`, darken(colour, VISIBLE)],
            ]),
        ),
        '--main-text-on-light': darken(colours.main),
        '--main-on-dark': colours.main === original.main ? '#c4b5ff' : lighten(colours.main),
        '--accent-on-dark': colours.accent === original.accent ? '#c4b5ff' : lighten(colours.accent),
        '--button-dark': colours.main === original.main ? '#bba8ff' : colours.main,
        '--button-text-dark': colours.main === original.main ? '#201344' : textOn(colours.main),
        '--ask-dark': colours.accent === original.accent ? '#bba8ff' : colours.accent,
        '--ask-text-dark': colours.accent === original.accent ? '#201344' : textOn(colours.accent),
    } as CSSProperties;
}

const coins: Record<string, keyof Colours> = {
    GBP: 'cash',
    USD: 'cash',
    EUR: 'cash',
    XBT: 'bitcoin',
    ETH: 'ethereum',
};

export const tone = (name: keyof Colours) =>
    ({
        '--tone': `var(--${name})`,
        '--on-tone': `var(--on-${name})`,
        '--tone-line': `var(--${name}-line)`,
    }) as CSSProperties;

/** One colour for each coin, wherever it appears. The rest share one. */
export const coinColour = (code: string) => `var(--${coins[code] ?? 'other'}-line)`;
export const coinTone = (code: string) => tone(coins[code] ?? 'other');
