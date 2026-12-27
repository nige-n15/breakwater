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
    { key: 'max_loss', label: 'Stop loss limit', unit: '£', min: 1, max: 10_000, help: 'Disables new buys.' },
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

const fields = [...limits, average, ...buying, ...selling];
/** Amounts that are always in range, to look at the signals alone. */
const allowed = Object.fromEntries(limits.map(({ key, min }) => [key, String(min)]));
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
}

export function draftOf(rules: Rules): Draft {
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
    };
}

const lossOf = ({ levels }: Draft) => {
    const { min, max } = stopLoss;
    const loss = levels.stop_loss.trim() === '' ? NaN : Number(levels.stop_loss);
    return Number.isInteger(loss) && loss >= min && loss <= max ? loss : null;
};

/**
 * Every other signal, worked out from the stop-loss. These are rules of thumb: aim to gain twice what is risked, follow
 * the price up from a little further away than the stop-loss, and use a longer average when there is more room to move.
 * The rest are the same for everyone. Nothing here has been shown to make money.
 */
export function signalsFrom(loss: number): Signals {
    const trail = Math.ceil(loss * 1.25);
    return {
        stop_loss: loss,
        take_profit: loss * 2,
        // Past its highest setting it would sell before the stop-loss could.
        trail: trail <= 50 ? trail : null,
        average_days: Math.min(200, Math.max(20, loss * 6 + 2)),
        above_average: 1,
        below_average: 1,
        calm: 15,
        greed: 75,
        dip: null,
        wait_hours: 24,
        second_look: true,
        buy_needs: null,
        sell_needs: null,
    };
}

/** The draft with every other signal worked out from its stop-loss, or as it was if that isn't a number yet. */
export function workedOut(draft: Draft): Draft {
    const loss = lossOf(draft);
    if (loss === null) {
        return draft;
    }
    const all = draftOf({ ...signalsFrom(loss), currency: draft.currency, coins: draft.coins } as Rules);
    const keep = <T>(from: Record<Key, T>, own: Record<Key, T>) => ({
        ...from,
        ...Object.fromEntries(limits.map(({ key }) => [key, own[key]])),
    });
    return { ...all, levels: keep(all.levels, draft.levels), on: keep(all.on, draft.on) };
}

/**
 * The stop-loss that every other signal was worked out from, or null if any was chosen by hand. While the stop-loss is
 * half typed, the others still show the last one.
 */
export function basis(draft: Draft): number | null {
    const loss = lossOf(draft) ?? Number(draft.levels.take_profit) / 2;
    const whole = rulesOf({
        ...draft,
        coins: ['any'],
        levels: { ...draft.levels, stop_loss: String(loss), ...allowed },
    });
    const from = whole && signalsFrom(loss);
    return from && signals.every((key) => whole[key] === from[key]) ? loss : null;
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

/** What a strategy does, leaving out what is switched off. */
export function describe({ signals }: Strategy) {
    const each = (list: Field[]) =>
        list.flatMap(({ key, label, unit }) => {
            const level = signals[key as keyof Signals] as number | null;
            return level === null ? [] : [`${label}: ${show(level / scale(key), unit)}`];
        });
    const look = signals.second_look ? ['The assistant can hold back a buy'] : [];
    const on = (which: Needs) => triggers[which].filter(({ key }) => signals[key as keyof Signals] !== null).length;
    const count = (which: Needs) => usual(which, signals[which], on(which));
    const [buy, sell] = [count('buy_needs'), count('sell_needs')];
    return {
        buysWhen: buy === null ? 'Buys when all agree' : `Buys when any ${buy} of ${on('buy_needs')} agree`,
        sellsWhen: sell === null ? 'Sells for any one' : `Sells at the stop-loss, or for any ${sell} of the others`,
        buys: [...each(buying), ...look],
        sells: each(selling),
        average: each([average]),
    };
}
