import { currencyName } from './markets';

/** Where a live bot's settings are. The first one needs no number. */
export const tradingPage = (bot: number, strategy?: number) => {
    const asks = [bot !== 1 && `bot=${bot}`, strategy !== undefined && `strategy=${strategy}`].filter(Boolean);
    return `/settings/trading${asks.length ? `?${asks.join('&')}` : ''}`;
};

/** The settings as the server keeps them. A signal is off when it is null. */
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
    /** How many buy triggers must be met. All that are on when it is null. */
    buy_needs: number | null;
    /** How many sell triggers must be met, besides the stop-loss. Any one when it is null. */
    sell_needs: number | null;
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
    'buy_needs',
    'sell_needs',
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

type Key = Exclude<keyof Rules, 'currency' | 'coins' | 'second_look' | 'buy_needs' | 'sell_needs'>;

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
    { key: 'biggest_buy', label: 'Max order', unit: '£', min: 5, max: 10_000 },
    { key: 'most_a_day', label: 'Max total spend in 24 hours', unit: '£', min: 5, max: 10_000 },
    {
        key: 'max_loss',
        label: 'Stop loss limit',
        unit: '£',
        min: 1,
        max: 10_000,
        help: 'The most you are happy to lose. Then it stops buying.',
    },
    {
        key: 'most_in_coins',
        label: '% Crypto',
        unit: '%',
        min: 1,
        max: 100,
        help: "It won't buy past this. It never sells to get back to it.",
    },
    { key: 'most_in_one', label: 'Max % in one coin', unit: '%', min: 1, max: 100 },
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
    {
        key: 'wait_hours',
        label: 'Wait between trades',
        unit: ' hours',
        min: 1,
        max: 168,
        help: "Always applies. It isn't a trigger.",
    },
];

export const selling: Field[] = [
    {
        key: 'stop_loss',
        label: 'Falls this far below what it paid',
        unit: '%',
        min: 1,
        max: 50,
        help: 'The stop-loss. Always on, and always sells by itself.',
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

/** The two groups of triggers. The stop-loss and the wait aren't counted, because they always apply. */
export const triggers = {
    buy_needs: buying.filter(({ start }) => start !== undefined),
    sell_needs: selling.filter(({ start }) => start !== undefined),
};
export type Needs = keyof typeof triggers;

/** How many must be met, or null for the usual: all of them to buy, and any one to sell. */
const usual = (which: Needs, needs: number | null, on: number) => {
    const count = needs === null ? null : Math.min(needs, on);
    return count === (which === 'buy_needs' ? on : 1) || on < 2 ? null : count;
};

/** What the number means, in a sentence. */
export function needing(which: Needs, needs: number | null, on: number) {
    const count = usual(which, needs, on);
    if (which === 'buy_needs') {
        return count === null
            ? 'All conditions must be met for buys to be enabled.'
            : `At least ${count} of the ${on} conditions must be met for buys to be enabled.`;
    }
    return count === null
        ? 'Any one condition triggers a sell.'
        : `At least ${count} of the ${on} conditions must be met to trigger a sell. The stop-loss still sells by itself.`;
}

/** The one number a strategy can be made from. */
export const stopLoss = selling[0];
/** The one number the amounts can be made from. */
export const lossLimit = limits.find(({ key }) => key === 'max_loss')!;

const fields = [...limits, average, ...buying, ...selling];
const scale = (key: Key) => (key === 'calm' ? 10 : 1);

/** What is in the form. Levels stay as typed, so a half-typed number is never saved or previewed. */
export interface Draft {
    currency: string;
    coins: string[];
    second_look: boolean;
    buy_needs: number | null;
    sell_needs: number | null;
    levels: Record<Key, string>;
    on: Record<Key, boolean>;
    /** Whether the rest of each half still follows from its one number. */
    leads: Record<Half, boolean>;
    made: Made;
}

/** `made` is only needed where the strategy can be changed. */
export function draftOf(rules: Rules, made: Made = { rise: [], dip: [] }): Draft {
    const each = <T>(value: (field: Field) => T) =>
        Object.fromEntries(fields.map((field) => [field.key, value(field)])) as Record<Key, T>;
    return {
        currency: rules.currency,
        coins: rules.coins,
        second_look: rules.second_look,
        buy_needs: rules.buy_needs,
        sell_needs: rules.sell_needs,
        levels: each(({ key, start }) => String(rules[key] === null ? start : rules[key] / scale(key))),
        on: each(({ key }) => rules[key] !== null),
        leads: { signals: worksOut(rules, 'signals', made), amounts: worksOut(rules, 'amounts', made) },
        made,
    };
}

/** Ready-made strategies, worked out by src/models/strategy.rs. */
export interface ReadyMade {
    /** Each made from its stop-loss in percent. */
    styles: { name: string; loss: number; about: string }[];
    /** Every signal that follows from a stop-loss of 1%, 2% and so on, when it follows a rise. */
    rise: Signals[];
    /** The same when it buys a dip. */
    dip: Signals[];
}

/** How it buys. The server keeps only the triggers, so this is worked out from which are on. */
export type Way = 'rise' | 'dip';
export type Made = Pick<ReadyMade, Way>;

const wayOf = (climbing: boolean, dip: boolean): Way | 'mix' => (climbing === dip ? 'mix' : dip ? 'dip' : 'rise');
export const wayOfDraft = ({ on }: Draft) => wayOf(on.above_average, on.dip);

/**
 * The amounts that follow from the loss limit: half of it for each order, and two orders a day. They don't depend on
 * the stop-loss, or choosing a safer one would mean bigger orders.
 */
export function amountsFrom(limit: number): Pick<Rules, 'biggest_buy' | 'most_a_day'> {
    const order = Math.max(5, Math.floor(limit / 2));
    return { biggest_buy: order, most_a_day: order * 2 };
}

/** About how many trades in a row must end at the stop-loss, with fees of about 1.6%, to lose the limit. */
export const lossesToReach = (limit: number, order: number, loss: number) =>
    Math.max(1, Math.floor((limit * 100) / (order * (loss + 1.6))));

const leaders = {
    signals: {
        key: 'stop_loss',
        from: (loss: number, made: Made, way: Way): Signals | undefined => made[way][loss - 1],
    },
    amounts: { key: 'max_loss', from: amountsFrom },
} as const;
/** The two halves of the settings, each worked out from one number until someone changes it by hand. */
export type Half = keyof typeof leaders;

/** A whole number in range, or null while it is missing or half typed. */
export function levelOf(draft: Draft, key: Key): number | null {
    const { min, max } = fields.find((field) => field.key === key)!;
    const level = draft.levels[key].trim() === '' ? NaN : Number(draft.levels[key]);
    return Number.isInteger(level) && level >= min && level <= max ? level : null;
}

const worksOut = (rules: Rules, half: Half, made: Made) => {
    const way = wayOf(rules.above_average !== null, rules.dip !== null) === 'dip' ? 'dip' : 'rise';
    const part = leaders[half].from(rules[leaders[half].key], made, way);
    return part !== undefined && Object.entries(part).every(([key, level]) => rules[key as keyof Rules] === level);
};

/** Works one half out from its number. Until that is a number, the others stay as they were. */
export function workedOut(draft: Draft, half: Half, way: Way = wayOfDraft(draft) === 'dip' ? 'dip' : 'rise'): Draft {
    const { key, from } = leaders[half];
    const level = levelOf(draft, key);
    const part: Partial<Rules> | undefined = level === null ? undefined : from(level, draft.made, way);
    if (part === undefined) {
        return draft;
    }
    // Only this half is read back, so the other's levels here don't matter.
    const next = draftOf({ ...part, currency: draft.currency, coins: draft.coins } as Rules);
    const mine = (one: Record<Key, unknown>) => Object.fromEntries(Object.entries(one).filter(([key]) => key in part));
    return {
        ...draft,
        ...(half === 'signals' && {
            second_look: next.second_look,
            buy_needs: next.buy_needs,
            sell_needs: next.sell_needs,
        }),
        levels: { ...draft.levels, ...mine(next.levels) } as Draft['levels'],
        on: { ...draft.on, ...mine(next.on) } as Draft['on'],
        leads: { ...draft.leads, [half]: true },
    };
}

/** The draft after someone changed part of one half by hand. */
export function byHand(draft: Draft, half: Half): Draft {
    // Whether the coins and the other half make sense yet has nothing to do with it.
    const others = half === 'signals' ? limits : [average, ...buying, ...selling];
    const levels = { ...draft.levels, ...Object.fromEntries(others.map(({ key, min }) => [key, String(min)])) };
    const rules = rulesOf({ ...draft, levels, coins: ['any'] });
    return { ...draft, leads: { ...draft.leads, [half]: rules !== null && worksOut(rules, half, draft.made) } };
}

/**
 * The draft, buying one way and not the other. If the rest was chosen by hand, only what the two ways differ in changes,
 * and a way to take a gain if there is none, because real money needs one.
 */
export function buyingBy(draft: Draft, way: Way): Draft {
    if (draft.leads.signals) {
        return workedOut(draft, 'signals', way);
    }
    const made = draft.made[way][(levelOf(draft, 'stop_loss') ?? 8) - 1];
    if (!made) {
        return draft;
    }
    const gains = draft.on.trail || draft.on.take_profit;
    const keys = [
        'above_average',
        'dip',
        'below_average',
        ...(gains ? [] : (['trail', 'take_profit'] as const)),
    ] as const;
    const next = { ...draft, on: { ...draft.on }, levels: { ...draft.levels } };
    for (const key of keys) {
        const level = made[key];
        next.on[key] = level !== null;
        if (level !== null && !draft.on[key]) {
            next.levels[key] = String(level);
        }
    }
    return byHand(next, 'signals');
}

/** What keeps it from buying much, if two of its triggers work against each other. src/trading/sense.rs finds the same. */
export function clash(draft: Draft): 'rise and dip' | 'dip and average' | null {
    const { on } = draft;
    const buys = switchedOn(draft, 'buy_needs');
    const sells = switchedOn(draft, 'sell_needs');
    if (on.above_average && on.dip) {
        return Math.min(draft.buy_needs ?? buys, buys) === buys ? 'rise and dip' : null;
    }
    return on.dip && on.below_average && Math.min(draft.sell_needs ?? 1, sells) === 1 ? 'dip and average' : null;
}

/** How many of a group's triggers are switched on. */
export const switchedOn = (draft: Draft, which: Needs) => triggers[which].filter(({ key }) => draft.on[key]).length;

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
    const needs = {
        buy_needs: usual('buy_needs', draft.buy_needs, switchedOn(draft, 'buy_needs')),
        sell_needs: usual('sell_needs', draft.sell_needs, switchedOn(draft, 'sell_needs')),
    };
    return coins.length ? ({ currency, coins, second_look, ...needs, ...levels } as Rules) : null;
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
        ['currency', 'Trading currency', currencyName(rules.currency)],
        ...fields.map(({ key, label, unit }): [keyof Rules, string, string] => {
            const level = rules[key];
            return [key, label, level === null ? 'off' : show(level / scale(key), unit)];
        }),
        ['buy_needs', 'Buy triggers needed', rules.buy_needs === null ? 'all' : `any ${rules.buy_needs}`],
        ['sell_needs', 'Sell triggers needed', `any ${rules.sell_needs ?? 1}`],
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

/** One reason to buy or sell, in the fewest words that say it. */
export interface Trigger {
    key: 'above_average' | 'calm' | 'greed' | 'dip' | 'stop_loss' | 'take_profit' | 'trail' | 'below_average';
    name: string;
    level: number;
    value: string;
    about: string;
}

/** What a strategy does, leaving out what is switched off. */
export function describe(signals: Signals) {
    const days = `its ${signals.average_days}-day average`;
    const from = (away: number, side: string) => (away === 0 ? side : `${away}% ${side.toLowerCase()}`);
    const words: Record<Trigger['key'], (level: number) => [name: string, value: string, about: string]> = {
        above_average: (level) => ['Climbing', from(level, 'Above'), days],
        calm: (level) => ['Calm day', `Under ${level / 10}×`, 'its usual daily move'],
        greed: (level) => ['Not greedy', `${level} or less`, 'Fear & Greed Index'],
        dip: (level) => ['On a dip', `${level}% below`, 'its 30-day high'],
        stop_loss: (level) => ['Stop-loss', `Down ${level}%`, 'on what it paid'],
        take_profit: (level) => ['Take-profit', `Up ${level}%`, 'on what it paid'],
        trail: (level) => ['Trailing stop', `Drops ${level}%`, 'from its best price'],
        below_average: (level) => ['Falling', from(level, 'Below'), days],
    };
    const each = (keys: Trigger['key'][]) =>
        keys.flatMap((key): Trigger[] => {
            const level = signals[key];
            if (level === null) {
                return [];
            }
            const [name, value, about] = words[key](level);
            return [{ key, name, level, value, about }];
        });
    const buys = each(['above_average', 'dip', 'calm', 'greed']);
    const sells = each(['stop_loss', 'take_profit', 'trail', 'below_average']);
    const buy = usual('buy_needs', signals.buy_needs, buys.length);
    const sell = usual('sell_needs', signals.sell_needs, sells.length - 1);

    return {
        buysWhen:
            buys.length === 0
                ? 'No buy triggers are on'
                : buys.length === 1
                  ? 'Buys when this is true'
                  : `Buys when ${buy === null ? 'all' : `any ${buy}`} of these are true`,
        sellsWhen:
            sells.length === 1
                ? 'Sells when this happens'
                : sell === null
                  ? 'Sells as soon as one of these happens'
                  : `Sells at the stop-loss, or when any ${sell} of the others happen`,
        buys,
        sells,
    };
}
