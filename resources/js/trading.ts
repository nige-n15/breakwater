import { currencyName } from './markets';

/** The settings as the server keeps them. A signal is off when it is null. */
/** Where a live bot's settings are. The first one needs no number. */
export const tradingPage = (bot: number, strategy?: number) => {
    const asks = [bot !== 1 && `bot=${bot}`, strategy !== undefined && `strategy=${strategy}`].filter(Boolean);
    return `/settings/trading${asks.length ? `?${asks.join('&')}` : ''}`;
};

export interface Rules {
    currency: string;
    coins: string[];
    most_in_coins: number;
    most_in_one: number;
    biggest_buy: number;
    most_a_day: number;
    stop_loss: number;
    max_loss: number;
    average_days: number;
    above_average: number | null;
    calm: number | null;
    dip: number | null;
    greed: number | null;
    wait_hours: number;
    second_look: boolean;
    below_average: number | null;
    trail: number | null;
    take_profit: number | null;
}

/** The settings that say when to trade. The others are how much it may use. */
const signals = [
    'average_days',
    'above_average',
    'calm',
    'dip',
    'greed',
    'wait_hours',
    'second_look',
    'stop_loss',
    'below_average',
    'trail',
    'take_profit',
] as const satisfies (keyof Rules)[];

export type Signals = Pick<Rules, (typeof signals)[number]>;

export interface Strategy {
    id: number;
    name: string;
    signals: Signals;
}

/** The same coins and amounts, traded by another strategy. */
export const withSignals = (rules: Rules, signals: Signals): Rules => ({ ...rules, ...signals });

export const follows = (rules: Rules, { signals: other }: Strategy) =>
    signals.every((key) => rules[key] === other[key]);

/** Another strategy that trades exactly like these settings. */
export const twin = (rules: Rules, strategies: Strategy[], chosen: number | null) =>
    strategies.find((one) => one.id !== chosen && follows(rules, one))?.name;

/** Something the server noticed about some settings, as in src/trading/sense.rs. */
export interface Finding {
    level: 'refuse' | 'warn';
    field: string;
    message: string;
}

export interface Choice {
    code: string;
    name: string;
}

type Key = Exclude<keyof Rules, 'currency' | 'coins' | 'second_look'>;

export interface Field {
    key: Key;
    label: string;
    /** Written before the number for pounds, and after it for anything else. */
    unit: '£' | '%' | ' days' | ' hours' | ' times usual' | '';
    min: number;
    max: number;
    /** What the level becomes when a signal is switched on. Fields without one are always on. */
    start?: number;
    help?: string;
}

// The server checks the same ranges in src/models/trader.rs. `calm` is in tenths there, and in whole ones here.
export const limits: Field[] = [
    { key: 'biggest_buy', label: 'Biggest single buy', unit: '£', min: 5, max: 10_000 },
    { key: 'most_a_day', label: 'Most to spend in 24 hours', unit: '£', min: 5, max: 10_000 },
    { key: 'max_loss', label: 'Stop buying after losing', unit: '£', min: 1, max: 10_000 },
    { key: 'most_in_coins', label: 'Most of your account in coins', unit: '%', min: 1, max: 100 },
    { key: 'most_in_one', label: 'Most of your account in one coin', unit: '%', min: 1, max: 100 },
];

export const average: Field = {
    key: 'average_days',
    label: 'Days in the average',
    unit: ' days',
    min: 5,
    max: 200,
    help: 'Fewer days reacts faster.',
};

export const buying: Field[] = [
    {
        key: 'above_average',
        label: 'At least this far above its average',
        unit: '%',
        min: 0,
        max: 50,
        start: 1,
        help: 'Buys when the price is climbing.',
    },
    {
        key: 'calm',
        label: "Today's move is at most",
        unit: ' times usual',
        min: 0.5,
        max: 5,
        start: 1.5,
        help: 'Skips sudden jumps and falls.',
    },
    {
        key: 'greed',
        label: 'Fear & Greed Index is at most',
        unit: '',
        min: 10,
        max: 100,
        start: 75,
        help: '100 is extreme greed. Skips buying in a rush.',
    },
    {
        key: 'dip',
        label: 'At least this far below its 30-day high',
        unit: '%',
        min: 1,
        max: 50,
        start: 5,
        help: 'Waits for a dip.',
    },
    { key: 'wait_hours', label: 'Wait between trades', unit: ' hours', min: 1, max: 168 },
];

export const selling: Field[] = [
    {
        key: 'stop_loss',
        label: 'Falls this far below what it paid',
        unit: '%',
        min: 1,
        max: 50,
        help: 'The stop-loss. Always on.',
    },
    {
        key: 'below_average',
        label: 'Falls this far below its average',
        unit: '%',
        min: 0,
        max: 50,
        start: 1,
        help: 'Sells when the price stops climbing.',
    },
    {
        key: 'trail',
        label: 'Falls this far from its best price',
        unit: '%',
        min: 1,
        max: 50,
        start: 10,
        help: 'Follows the price up, to keep some of a gain.',
    },
    {
        key: 'take_profit',
        label: 'Rises this far above what it paid',
        unit: '%',
        min: 1,
        max: 200,
        start: 20,
        help: 'Takes the gain and sells.',
    },
];

const fields = [...limits, average, ...buying, ...selling];
const scale = (key: Key) => (key === 'calm' ? 10 : 1);

/** What is in the form. Levels stay as typed, so a half-typed number is never saved or previewed. */
export interface Draft {
    currency: string;
    coins: string[];
    second_look: boolean;
    levels: Record<Key, string>;
    on: Record<Key, boolean>;
}

export function draftOf(rules: Rules): Draft {
    const each = <T>(value: (field: Field) => T) =>
        Object.fromEntries(fields.map((field) => [field.key, value(field)])) as Record<Key, T>;
    return {
        currency: rules.currency,
        coins: rules.coins,
        second_look: rules.second_look,
        levels: each(({ key, start }) => String(rules[key] === null ? start : rules[key] / scale(key))),
        on: each(({ key }) => rules[key] !== null),
    };
}

/** Null while something is missing or out of range. */
export function rulesOf(draft: Draft): Rules | null {
    const levels: Partial<Record<Key, number | null>> = {};
    for (const { key, min, max } of fields) {
        const level = Number(draft.levels[key]);
        const whole = Math.round(level * scale(key));
        const good = draft.levels[key].trim() !== '' && level >= min && level <= max;
        if (draft.on[key] && (!good || Math.abs(whole - level * scale(key)) > 1e-9)) {
            return null;
        }
        levels[key] = draft.on[key] ? whole : null;
    }
    const { currency, coins, second_look } = draft;
    return coins.length ? ({ currency, coins, second_look, ...levels } as Rules) : null;
}

export interface Difference {
    key: keyof Rules;
    text: string;
}

/** Every setting that differs, in words. */
export function differences(before: Rules, after: Rules, coins: Choice[]): Difference[] {
    const list = (rules: Rules) =>
        rules.coins.map((code) => coins.find((coin) => coin.code === code)?.name ?? code).join(', ') || 'none';
    const words = (rules: Rules): [keyof Rules, string, string][] => [
        ['coins', 'Coins', list(rules)],
        ['currency', 'Pays with', currencyName(rules.currency)],
        ...fields.map(({ key, label, unit }): [keyof Rules, string, string] => {
            const level = rules[key];
            return [key, label, level === null ? 'off' : show(level / scale(key), unit)];
        }),
        ['second_look', 'The assistant can hold back a buy', rules.second_look ? 'on' : 'off'],
    ];
    const now = words(before);
    return words(after)
        .map(([key, label, value], i) => ({ key, label, was: now[i][2], value }))
        .filter(({ was, value }) => was !== value)
        .map(({ key, label, was, value }) => ({ key, text: `${label}: ${was} to ${value}` }));
}

export const show = (level: number, unit: Field['unit']) =>
    unit === '£' ? `£${level.toLocaleString('en-GB')}` : `${level}${unit}`;

/** What a strategy does, leaving out what is switched off. */
export function describe({ signals }: Strategy) {
    const each = (list: Field[]) =>
        list.flatMap(({ key, label, unit }) => {
            const level = signals[key as keyof Signals] as number | null;
            return level === null ? [] : [`${label}: ${show(level / scale(key), unit)}`];
        });
    const look = signals.second_look ? ['The assistant can hold back a buy'] : [];
    return { buys: [...each(buying), ...look], sells: each(selling), average: each([average]) };
}
