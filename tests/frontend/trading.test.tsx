/// <reference types="vite/client" />
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vite-plus/test';

import AutomaticProblems, { type AutomaticTrading } from '../../resources/js/components/Automatic';
import NextCheck, { type Decision } from '../../resources/js/components/NextCheck';
import { Result, type Past } from '../../resources/js/components/PastPrices';
import Trading, { type Props } from '../../resources/js/pages/Trading';
import {
    average,
    buying,
    differences,
    draftOf,
    limits,
    rulesOf,
    selling,
    type Rules,
} from '../../resources/js/trading';
import server from '../../src/models/trader.rs?raw';

vi.mock('@inertiajs/react', () => ({
    Link: 'a',
    router: {},
    usePoll: () => {},
    useHttp: () => ({ transform: () => {}, get: async () => {}, post: async () => {} }),
}));

const rules: Rules = {
    currency: 'GBP',
    coins: ['XBT'],
    most_in_coins: 60,
    most_in_one: 30,
    biggest_buy: 10,
    most_a_day: 20,
    stop_loss: 8,
    max_loss: 20,
    average_days: 50,
    above_average: 1,
    calm: 15,
    dip: null,
    greed: 75,
    wait_hours: 24,
    second_look: true,
    below_average: 1,
    trail: null,
    take_profit: null,
};
const coins = [
    { code: 'XBT', name: 'Bitcoin' },
    { code: 'ETH', name: 'Ethereum' },
];
const props: Props = {
    colours: null,
    canChange: true,
    hasTwoFactor: true,
    rules,
    waiting: null,
    suggestion: null,
    coins,
    buying: false,
    lostOut: false,
    halted: null,
    problem: null,
    started: false,
    holding: false,
    cap: 100,
    nextCheck: null,
    made: null,
    orders: [],
};
const page = (changes: Partial<Props> = {}) => renderToStaticMarkup(<Trading {...props} {...changes} />);

describe('the settings form', () => {
    it('gives back exactly the settings it was given', () => {
        expect(rulesOf(draftOf(rules))).toEqual(rules);
        const others = { ...rules, dip: 7, calm: 23, trail: 4, take_profit: 30, greed: null, second_look: false };
        expect(rulesOf(draftOf(others))).toEqual(others);
    });

    it('waits until everything typed makes sense', () => {
        const typing = (key: 'biggest_buy' | 'calm' | 'dip', level: string) => {
            const draft = draftOf(rules);
            return rulesOf({ ...draft, levels: { ...draft.levels, [key]: level } });
        };
        for (const level of ['', ' ', '4', '10001', '12.5', 'ten']) {
            expect(typing('biggest_buy', level), level).toBeNull();
        }
        expect(typing('biggest_buy', '12')?.biggest_buy).toBe(12);
        expect(typing('calm', '1.75')).toBeNull();
        expect(typing('calm', '2.3')?.calm).toBe(23);
        // A signal that is off isn't used, whatever its box says.
        expect(typing('dip', '')?.dip).toBeNull();
        expect(rulesOf({ ...draftOf(rules), coins: [] })).toBeNull();
    });

    it('lists each change in words', () => {
        expect(differences(rules, rules, coins)).toEqual([]);
        const after = { ...rules, coins: ['XBT', 'ETH'], biggest_buy: 1500, calm: 20, greed: null, second_look: false };
        expect(differences(rules, after, coins).map(({ text }) => text)).toEqual([
            'Coins: Bitcoin to Bitcoin, Ethereum',
            'Biggest single buy: £10 to £1,500',
            "Today's move is at most: 1.5 times usual to 2 times usual",
            'Fear & Greed Index is at most: 75 to off',
            'The assistant can hold back a buy: on to off',
        ]);
    });

    it('allows the same range as the server', () => {
        for (const { key, min, max } of [...limits, average, ...buying, ...selling]) {
            const range = new RegExp(`between\\(([\\d_]+), ([\\d_]+)\\)[^\\n]*\\n\\s*pub ${key}:`).exec(server);
            const [low, high] = (range ?? []).slice(1).map((level) => Number(level.replaceAll('_', '')));
            const scale = key === 'calm' ? 10 : 1;
            expect([min * scale, max * scale], key).toEqual([low, high]);
        }
    });
});

describe('the Trading page', () => {
    it('says it uses real money before it is switched on', () => {
        const off = page();
        expect(off).toContain('Automatic trading is off');
        expect(off).toContain('real money');
        expect(off).toContain('using up to £100.00 in total');
        expect(off).toContain('authenticator app');
        expect(off).not.toContain('Switch it off');
    });

    it('needs two-step sign-in and the server limit first', () => {
        const unready = page({ hasTwoFactor: false, cap: null });
        expect(unready).toContain('You need two-step sign-in to switch it on.');
        expect(unready).toContain('LIVE_MAX_GBP');
        expect(unready).not.toContain('one-time-code');
    });

    it('offers both ways to stop while it holds something', () => {
        expect(page({ buying: true })).toContain('Switch it off');
        const holding = page({ buying: true, holding: true });
        expect(holding).toContain('Stop buying');
        expect(holding).toContain('Stop, and leave the coins to me');
        expect(page({ holding: true })).toContain('It still sells what it bought');
    });

    it('asks for a check on Kraken before anything else when it has halted', () => {
        const halted = page({ halted: 'Kraken has no final answer for the last order', buying: true });
        expect(halted).toContain('I&#x27;ve checked');
        expect(halted.indexOf('Open Kraken')).toBeLessThan(halted.indexOf('has halted'));
        expect(halted).not.toContain('Switch it on');
    });

    it('shows riskier settings that are waiting', () => {
        const waiting = page({ waiting: { rules: { ...rules, biggest_buy: 15 }, at: 1_800_000_000 } });
        expect(waiting).toContain('Biggest single buy: £10 to £15');
        expect(waiting).toContain('Cancel these');
    });

    it('fills in what the assistant suggests, with its reasons, but saves nothing', () => {
        const suggestion = { id: 1, rules: { ...rules, max_loss: 15 }, reasons: { max_loss: 'You can spare £15.' } };
        const suggested = page({ suggestion });
        expect(suggested).toContain('Stop buying after losing: £20 to £15');
        expect(suggested).toContain('You can spare £15.');
        expect(suggested).toMatch(/id="max_loss"[^>]*value="15"/);
        expect(suggested).toContain('Nothing changes until you save.');
        expect(suggested).toContain('Save settings');
        expect(suggested).toContain('No thanks');
        expect(page()).not.toContain('The assistant suggests');
    });

    it('lets a read-only person look but not change', () => {
        const viewer = page({ canChange: false, buying: true, holding: true, halted: 'Kraken is unsure' });
        for (const words of ['class="button stop"', 'Switch it on', 'Saved', 'I&#x27;ve checked']) {
            expect(viewer).not.toContain(words);
        }
        expect(viewer).toContain('<fieldset class="levels" disabled="">');
        expect(viewer).toContain('Next check-in');
    });

    it('says what it did, why, and what it is waiting to hear', () => {
        const order = { time: 1_800_000_000, coin: 'XBT', name: 'Bitcoin', why: 'It was time.', note: null };
        const done = page({
            orders: [
                { ...order, id: 2, side: 'sell', amount: null },
                { ...order, id: 1, side: 'buy', amount: '£9.97', note: 'A quiet few hours.' },
            ],
        });
        expect(done).toContain('Selling Bitcoin. Waiting for Kraken');
        expect(done).toContain('Bought £9.97 of Bitcoin');
        expect(done).toContain('A quiet few hours.');
    });
});

describe('past prices', () => {
    const day = 86_400;
    const past: Past = {
        from: 0,
        to: 520 * day,
        start: 300e8,
        made: -1.42e8,
        worst_fall: 3.18e8,
        trades: 14,
        good: 5,
        still_open: 1,
        stopped: null,
        kept: 2.5e8,
        kept_worst_fall: 5.92e8,
    };
    const shown = (more: Partial<Past> = {}) =>
        renderToStaticMarkup(<Result past={{ ...past, ...more }} rules={rules} />);

    it('shows a loss as plainly as a gain, beside simply keeping the coin', () => {
        const result = shown();
        for (const words of ['The last 17 months', 'Lost £1.42', 'Down £3.18 at worst', 'Made £2.50', '14 finished']) {
            expect(result).toContain(words);
        }
        expect(result).toContain('show what comes next');
    });

    it('says when it stopped, or never bought', () => {
        expect(shown({ stopped: 300 * day })).toContain('reached your loss limit on');
        expect(shown({ trades: 0, still_open: 0 })).toContain('have bought anything');
    });
});

describe('the next check-in', () => {
    const decision = (action: Decision['action']): Decision => ({
        code: 'XBT',
        name: 'Bitcoin',
        action,
        amount: action === 'wait' ? null : '£10.00',
        reason: 'A reason.',
        checks: [
            { name: 'Total loss', ok: true, detail: 'Fine' },
            { name: 'Fear & Greed', ok: false, detail: 'Too high' },
        ],
    });
    const next = (action: Decision['action'], more: Partial<Parameters<typeof NextCheck>[0]> = {}) =>
        renderToStaticMarkup(
            <NextCheck
                seen={{
                    key: '',
                    outlook: { decisions: [decision(action)], delayed: false, needsCode: false },
                    problem: null,
                    current: true,
                }}
                buying
                holding={false}
                changed={false}
                ready
                at={1_800_000_000}
                {...more}
            />,
        );

    it('only says it will trade when it really will', () => {
        expect(next('buy')).toContain('Buys £10.00');
        expect(next('buy', { buying: false })).toContain('Would buy £10.00');
        expect(next('buy', { buying: false })).toContain('only what it would do');
        expect(next('buy', { changed: true })).toContain('Would buy £10.00');
        expect(next('sell', { buying: false, holding: true })).toContain('Sells £10.00');
        expect(next('buy', { buying: false, holding: true })).toContain('Would buy £10.00');
        expect(next('wait')).toContain('1 of 2 checks agree');
    });

    it('never passes off an old answer as a new one', () => {
        const seen = { key: '', outlook: null, problem: 'Kraken is busy.', current: true };
        expect(next('buy', { seen })).toContain('Kraken is busy.');
        const old = { ...seen, outlook: { decisions: [decision('buy')], delayed: false, needsCode: false } };
        expect(next('buy', { seen: { ...old, problem: null, current: false } })).toContain('class="cards old"');
    });
});

describe('the front page', () => {
    const quiet: AutomaticTrading = { on: true, lostOut: false, halted: null, problem: null, unchecked: [] };
    const front = (changes: Partial<AutomaticTrading>, canChange = true) =>
        renderToStaticMarkup(<AutomaticProblems automatic={{ ...quiet, ...changes }} canChange={canChange} />);
    const unchecked = [{ id: 1, time: 1_800_000_000, side: 'buy', name: 'Bitcoin', amount: '£9.97' }];

    it('warns strongly after every automatic order until someone has checked it', () => {
        expect(front({})).toBe('');
        const warning = front({ unchecked });
        expect(warning).toContain('CHECK THIS YOURSELF ON KRAKEN NOW');
        expect(warning).toContain('Bought £9.97 of Bitcoin');
        expect(warning).toContain('I&#x27;ve checked');
        expect(front({ unchecked }, false)).not.toContain('I&#x27;ve checked');
    });

    it('says when it has stopped by itself', () => {
        expect(front({ lostOut: true })).toContain('reached your loss limit');
        expect(front({ halted: 'Kraken is unsure' })).toContain('Automatic trading has halted. Kraken is unsure.');
        expect(front({ problem: 'Kraken is busy.' })).toContain('Kraken is busy.');
    });
});
