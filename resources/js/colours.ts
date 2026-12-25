import type { CSSProperties } from 'react';

/** What everyone starts with. The coins stay apart for colour-blind readers. */
export const original = {
    main: '#0a6cff',
    accent: '#ff6200',
    cash: '#0a6cff',
    bitcoin: '#ff6200',
    ethereum: '#6a11cb',
    other: '#5a6872',
};

export type Colours = typeof original;

/** The lightest thing coloured text sits on in the dark part of the page. */
const DEEP = '#17384b';
/** The least contrast that is easy to read. */
const READABLE = 4.5;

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

/** The same colour, lightened only as far as it takes to read it on the dark part of the page. */
export function lighten(colour: string) {
    let light = colour;
    for (let white = 0.05; contrast(light, DEEP) < READABLE; white += 0.05) {
        light = `#${channels(colour)
            .map((value) =>
                Math.round(value + (255 - value) * white)
                    .toString(16)
                    .padStart(2, '0'),
            )
            .join('')}`;
    }
    return light;
}

/** Gives a page its colours. Anyone's choice stays readable, whatever they pick. */
export function palette(chosen: Colours | null = null) {
    const colours = { ...original, ...chosen };

    return {
        ...Object.fromEntries(
            Object.entries(colours).flatMap(([name, colour]) => [
                [`--${name}`, colour],
                [`--on-${name}`, textOn(colour)],
            ]),
        ),
        '--main-light': lighten(colours.main),
        '--accent-light': lighten(colours.accent),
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
    ({ '--tone': `var(--${name})`, '--on-tone': `var(--on-${name})` }) as CSSProperties;

/** One colour for each coin, wherever it appears. The rest share one. */
export const coinTone = (code: string) => tone(coins[code] ?? 'other');
